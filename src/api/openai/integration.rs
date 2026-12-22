use super::*;
use crate::{
    policy::{PolicyEngine, StaticPolicy},
    provider::openai_compatible::OpenAiCompatibleClient,
};
use serde_json::json;

#[tokio::test]
#[ignore = "binds a local mock upstream"]
async fn routes_only_eligible_requests_and_checks_concrete_model_denials() {
    use crate::auth::AuthMode;
    use axum::{Router, routing::post};
    use std::sync::{Arc, Mutex};

    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let upstream = Router::new().route(
        "/v1/chat/completions",
        post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let seen = seen.clone();
            async move {
                assert!(!headers.contains_key("x-garden-api-key"));
                let model = body["model"].as_str().unwrap().to_owned();
                seen.lock().unwrap().push(model.clone());
                if model == "classifier-timeout" {
                    std::future::pending::<()>().await;
                }
                if model.starts_with("classifier") {
                    let content = if model == "classifier-invalid" {
                        "not JSON"
                    } else {
                        "{\"intent\":\"debugging\",\"complexity\":\"high\"}"
                    };
                    Json(json!({"choices":[{"message":{"content":content}}]}))
                } else {
                    assert_eq!(body["messages"].as_array().unwrap().len(), 2);
                    assert_eq!(
                        body["tools"].as_array().unwrap().len(),
                        usize::from(model != "chosen")
                    );
                    Json(json!({"model":model}))
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenAiCompatibleClient::new(format!("http://{}", listener.local_addr().unwrap()));
    let server = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    for (mode, model, classifier, denied_model, expected_status, expected_calls) in [
        ("off", "baseline", "classifier", "", 200, vec!["baseline"]),
        (
            "shadow",
            "baseline",
            "classifier",
            "",
            200,
            vec!["classifier", "baseline"],
        ),
        ("shadow", "auto", "classifier", "", 400, vec![]),
        (
            "active",
            "baseline",
            "classifier",
            "",
            200,
            vec!["baseline"],
        ),
        (
            "active",
            "auto",
            "classifier",
            "",
            200,
            vec!["classifier", "chosen"],
        ),
        (
            "active",
            "auto",
            "classifier",
            "chosen",
            403,
            vec!["classifier"],
        ),
        ("active", "auto", "classifier", "auto", 403, vec![]),
        (
            "shadow",
            "baseline",
            "classifier",
            "chosen",
            200,
            vec!["classifier", "baseline"],
        ),
        (
            "shadow",
            "baseline",
            "classifier-invalid",
            "",
            200,
            vec!["classifier-invalid", "baseline"],
        ),
        (
            "active",
            "auto",
            "classifier-invalid",
            "",
            200,
            vec!["classifier-invalid", "fallback"],
        ),
        (
            "active",
            "auto",
            "classifier-timeout",
            "",
            200,
            vec!["classifier-timeout", "fallback"],
        ),
    ] {
        let mut rules: Vec<StaticPolicy> = serde_json::from_value(json!([
            {"name":"debug", "phase":"before_model", "if":{"intent":"debugging", "model":"auto", "request_json_equals":{"pointer":"/model","value":"auto"}}, "then":{"effect":"route","model":"target"}},
            {"name":"restrict", "phase":"before_model", "if":{"model":"chosen"}, "then":{"effect":"disable_tools", "tools":["read"]}},
            {"name":"append_once", "phase":"before_input", "if":{"always":true}, "then":{"effect":"augment","mode":"append","messages":[{"role":"system","content":"extra"}]}}
        ])).unwrap();
        if !denied_model.is_empty() {
            rules.push(serde_json::from_value(json!({"name":"blocked", "phase":"before_input", "if":{"request_json_equals":{"pointer":"/model","value":denied_model}}, "then":{"effect":"deny"}})).unwrap());
        }
        let mut state = AppState::new(
            client.clone(),
            Default::default(),
            PolicyEngine::from_policies(rules),
        )
        .with_auth_mode(AuthMode::Required);
        let timeout = if classifier == "classifier-timeout" {
            80
        } else {
            1500
        };
        state.routing = serde_yaml::from_str(&format!("mode: {mode}\nclassifier: {classifier}\nclassification_timeout_ms: {timeout}\nclassification_tenants: [tenant]\ndefault: default\nmodels:\n  target: {{id: chosen, tools: true, context_window: 4096}}\n  default: {{id: fallback, tools: true, context_window: 4096}}\n")).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer caller"));
        headers.insert("x-garden-tenant", HeaderValue::from_static("tenant"));
        let result = chat_completions(
            State(state.clone()),
            Some(axum::Extension(crate::auth::AuthContext {
                key_id: "key".into(),
                tenant_id: "tenant".into(),
                app_id: "app".into(),
            })),
            headers,
            Json(json!({"model":model,"messages":[{"role":"user","content":"debug"}], "tools":[{"type":"function","function":{"name":"read"}}]})),
        )
        .await;
        let status = result.map_or_else(|error| error.status, |response| response.status());
        assert_eq!(status.as_u16(), expected_status);
        if mode == "shadow"
            && expected_status == 200
            && classifier == "classifier"
            && denied_model.is_empty()
        {
            let snapshot = state.lifecycle_store.list().pop().unwrap();
            let event = snapshot
                .events
                .iter()
                .find(|event| event.name == "route.selected")
                .unwrap();
            assert_eq!(event.details["suggestion"]["model"], "chosen");
            assert_eq!(event.details["actual_model"], "baseline");
        }
        assert_eq!(std::mem::take(&mut *calls.lock().unwrap()), expected_calls);
    }
    server.abort();
}

#[tokio::test]
#[ignore = "binds a local mock upstream"]
async fn streams_tool_deltas_and_records_one_outcome_per_request() {
    use axum::{
        Router,
        body::{Body, Bytes},
        routing::post,
    };
    use futures_util::StreamExt;
    use std::{io, sync::Arc, time::Duration};
    use tokio::sync::Notify;

    let release = Arc::new(Notify::new());
    let gate = release.clone();
    let upstream = Router::new().route("/v1/chat/completions", post(move |Json(body): Json<Value>| {
        let gate = gate.clone();
        async move {
            let model = body["model"].as_str().unwrap();
            if model == "rejected" {
                return (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error":{"message":"rate limit"}}))).into_response();
            }
            let scenario = match model { "eof" => "eof", "idle" | "disconnect" => "wait", _ => "done" };
            let data = futures_util::stream::unfold((0, scenario, gate), |(part, scenario, gate)| async move {
                let chunk = match part {
                    0 => "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0}]}}]}\n\n",
                    1 if scenario == "done" => { gate.notified().await; "data: [DO" },
                    2 if scenario == "done" => "NE]\n\n",
                    1 if scenario == "wait" => std::future::pending::<&str>().await,
                    _ => return None,
                };
                Some((Ok::<_, io::Error>(Bytes::from_static(chunk.as_bytes())), (part + 1, scenario, gate)))
            });
            ([("content-type", "text/event-stream")], Body::from_stream(data)).into_response()
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenAiCompatibleClient::new(format!("http://{}", listener.local_addr().unwrap()));
    let server = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    let mut state = AppState::new(client, Default::default(), PolicyEngine::default());
    state.stream_idle_timeout = Duration::from_millis(150);
    for (model, expected) in [
        ("done", "stream_completed"),
        ("eof", "stream_incomplete_eof"),
        ("idle", "stream_idle_timeout"),
        ("disconnect", "stream_client_disconnected"),
        ("rejected", "request_completed"),
    ] {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer caller"));
        let response = chat_completions(State(state.clone()), None, headers, Json(json!({"model":model,"stream":true,"messages":[
            {"role":"user","content":"Read the file"},
            {"role":"assistant","tool_calls":[{"id":"call","type":"function","function":{"name":"read","arguments":"{}"}}]},
            {"role":"tool","tool_call_id":"call","content":"read-only result"},
            {"role":"user","content":"Go ahead"}
        ]}))).await.unwrap();
        let id = response.headers()[GARDEN_REQUEST_ID_HEADER]
            .to_str()
            .unwrap()
            .to_owned();
        if model == "rejected" {
            assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
            assert_eq!(response.headers()["content-type"], "application/json");
        } else {
            assert_eq!(response.headers()["content-type"], "text/event-stream");
            let mut body = response.into_body().into_data_stream();
            let first = body.next().await.unwrap().unwrap();
            assert!(String::from_utf8_lossy(&first).contains("tool_calls"));
            assert!(state.lifecycle_store.get(&id).is_none());
            match model {
                "done" => {
                    release.notify_one();
                    let mut remaining = Vec::new();
                    while let Some(chunk) = body.next().await {
                        remaining.extend_from_slice(&chunk.unwrap());
                    }
                    assert_eq!(remaining, b"data: [DONE]\n\n");
                }
                "eof" | "idle" => assert!(body.next().await.unwrap().is_err()),
                _ => drop(body),
            }
        }
        let snapshot = state.lifecycle_store.get(&id).unwrap();
        assert_eq!(
            snapshot
                .events
                .iter()
                .filter(|event| event.name == expected)
                .count(),
            1
        );
        assert_eq!(
            snapshot
                .events
                .iter()
                .filter(|event| matches!(
                    event.name.as_str(),
                    "request_completed" | "request_failed"
                ))
                .count(),
            1
        );
        assert_eq!(
            snapshot
                .events
                .iter()
                .any(|event| event.name == "stream_first_token"),
            model != "rejected"
        );
    }
    server.abort();
}
