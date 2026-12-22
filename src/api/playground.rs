use std::collections::BTreeMap;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    api::openai::ChatCompletionRequest,
    classification::{Classification, Intent},
    domain::RequestMetadata,
    identity::TenantScope,
    policy::{PolicyContext, PolicyDecision, PolicyEffect, PolicyEngine, StaticPolicy},
    routing::check_resolved_model,
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct PlaygroundEvaluationRequest {
    pub policy: StaticPolicy,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    pub request: Value,
    pub classification: Option<Classification>,
    #[serde(default)]
    pub response: Option<Value>,
    #[serde(default)]
    pub tenant_id: Option<String>,
    #[serde(default)]
    pub app_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PlaygroundEvaluationResponse {
    pub matched: bool,
    pub decision: PolicyDecision,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<Value>,
}

pub async fn evaluate_policy(
    State(state): State<AppState>,
    Json(input): Json<PlaygroundEvaluationRequest>,
) -> Result<Json<PlaygroundEvaluationResponse>, PlaygroundError> {
    state
        .routing
        .validate_policy(&input.policy)
        .map_err(PlaygroundError::policy)?;
    if input.app_id.is_some() && input.tenant_id.is_none() {
        return Err(PlaygroundError::request("app scope requires a tenant"));
    }
    if let Some(tenant_id) = &input.tenant_id
        && !state
            .storage
            .scope_exists(tenant_id, input.app_id.as_deref())
            .map_err(|error| PlaygroundError::internal(error.to_string()))?
    {
        return Err(PlaygroundError::request("selected scope does not exist"));
    }
    let mut headers = build_headers(input.headers)?;
    if let Some(tenant_id) = &input.tenant_id {
        headers.remove("x-garden-tenant");
        headers.remove("x-garden-app");
        headers.insert(
            "x-garden-tenant",
            HeaderValue::from_str(tenant_id)
                .map_err(|error| PlaygroundError::headers(error.to_string()))?,
        );
        if let Some(app_id) = &input.app_id {
            headers.insert(
                "x-garden-app",
                HeaderValue::from_str(app_id)
                    .map_err(|error| PlaygroundError::headers(error.to_string()))?,
            );
        }
    }
    let chat_request = ChatCompletionRequest::from_body(&input.request)
        .map_err(|error| PlaygroundError::request(error.message()))?;

    let relay_request = chat_request.into_relay_request(RequestMetadata::from_headers(&headers));
    let phase = input.policy.phase;
    let route_policy = input
        .policy
        .route_alias()
        .map_err(PlaygroundError::policy)?
        .is_some();
    let policy_name = input.policy.name.clone();
    let engine = PolicyEngine::from_policies(vec![input.policy]);
    let ctx = PolicyContext {
        headers: &headers,
        request: &relay_request,
        request_body: &input.request,
        response_body: input.response.as_ref(),
    };
    if route_policy {
        let classification = input.classification.ok_or_else(|| {
            PlaygroundError::request("provide sample classification for route rules")
        })?;
        let rule = if classification.intent == Intent::Unknown {
            None
        } else {
            engine
                .select_route(&ctx, None, &classification)
                .map_err(PlaygroundError::unavailable)?
        };
        let matched = rule.is_some();
        let effects = rule
            .as_ref()
            .map(|rule| PolicyEffect::Route {
                model: rule.alias.clone(),
            })
            .into_iter()
            .collect();
        let fallback = if classification.intent == Intent::Unknown {
            "unknown_intent"
        } else {
            "no_match"
        };
        let route = state.routing.suggest(rule, &input.request, fallback);
        let scope = input
            .tenant_id
            .as_deref()
            .map(|tenant| match input.app_id.as_deref() {
                Some(app) => TenantScope::app(tenant, app),
                None => TenantScope::tenant(tenant),
            });
        let route = if let Some(route) = route {
            match check_resolved_model(&state.policy_engine, &ctx, scope.as_ref(), route.model)
                .map_err(PlaygroundError::unavailable)?
            {
                Some(deny) => serde_json::json!({"denied_by": deny.policy_name}),
                None => serde_json::json!(route),
            }
        } else {
            Value::Null
        };
        return Ok(Json(PlaygroundEvaluationResponse {
            matched,
            decision: PolicyDecision {
                policy_id: "draft".into(),
                policy_name,
                phase,
                matched,
                effects,
            },
            route: Some(route),
        }));
    }
    let decisions = engine
        .evaluate(phase, &ctx)
        .map_err(PlaygroundError::unavailable)?;
    let decision = decisions
        .into_iter()
        .next()
        .ok_or_else(|| PlaygroundError::internal("simulation produced no decision"))?;

    Ok(Json(PlaygroundEvaluationResponse {
        matched: decision.matched,
        decision,
        route: None,
    }))
}

fn build_headers(headers: BTreeMap<String, String>) -> Result<HeaderMap, PlaygroundError> {
    let mut result = HeaderMap::new();
    for (name, value) in headers {
        let name = HeaderName::try_from(name.as_str())
            .map_err(|error| PlaygroundError::headers(format!("invalid header name: {error}")))?;
        let value = HeaderValue::try_from(value.as_str()).map_err(|error| {
            PlaygroundError::headers(format!("invalid value for header '{name}': {error}"))
        })?;
        result.insert(name, value);
    }
    Ok(result)
}

#[derive(Debug)]
pub struct PlaygroundError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl PlaygroundError {
    fn unavailable(error: anyhow::Error) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "policy_unavailable",
            message: error.to_string(),
        }
    }

    fn policy(error: anyhow::Error) -> Self {
        Self::bad_request("invalid_policy", error.to_string())
    }

    fn request(message: impl Into<String>) -> Self {
        Self::bad_request("invalid_request", message)
    }

    fn headers(message: impl Into<String>) -> Self {
        Self::bad_request("invalid_headers", message)
    }

    fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code,
            message: message.into(),
        }
    }

    fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "simulation_error",
            message: message.into(),
        }
    }
}

impl IntoResponse for PlaygroundError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(serde_json::json!({
                "error": self.code,
                "message": self.message,
            })),
        )
            .into_response()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::policy::{
        PolicyPhase, StaticAction, StaticCondition, StaticEffect, StaticEffectKind,
    };
    use crate::{provider::openai_compatible::OpenAiCompatibleClient, state::LifecycleStore};

    use super::*;

    fn tenant_policy() -> StaticPolicy {
        StaticPolicy {
            name: "require_tenant".to_owned(),
            phase: PolicyPhase::BeforeModel,
            condition: StaticCondition {
                missing_header: Some("x-garden-tenant".to_owned()),
                ..StaticCondition::default()
            },
            action: StaticAction::Single(StaticEffect {
                effect: StaticEffectKind::Deny,
                model: None,
                reason: Some("Tenant header is required.".to_owned()),
                level: None,
                message: None,
                tools: None,
                mode: None,
                messages: None,
            }),
        }
    }

    fn sample_request() -> Value {
        json!({
            "model": "gpt-4.1-mini",
            "messages": [{ "role": "user", "content": "hello" }]
        })
    }

    fn test_state() -> AppState {
        AppState::new(
            OpenAiCompatibleClient::new("http://127.0.0.1:1".to_owned()),
            LifecycleStore::default(),
            PolicyEngine::default(),
        )
    }

    #[tokio::test]
    async fn evaluates_a_draft_without_persisting_it() {
        let Json(result) = evaluate_policy(
            State(test_state()),
            Json(PlaygroundEvaluationRequest {
                policy: tenant_policy(),
                headers: BTreeMap::new(),
                request: sample_request(),
                classification: None,
                response: None,
                tenant_id: None,
                app_id: None,
            }),
        )
        .await
        .expect("evaluation succeeds");

        assert!(result.matched);
        assert_eq!(result.decision.policy_name, "require_tenant");
        assert_eq!(result.decision.effects.len(), 1);
    }

    #[tokio::test]
    async fn sample_headers_can_make_the_policy_not_match() {
        let Json(result) = evaluate_policy(
            State(test_state()),
            Json(PlaygroundEvaluationRequest {
                policy: tenant_policy(),
                headers: BTreeMap::from([("x-garden-tenant".to_owned(), "tenant_123".to_owned())]),
                request: sample_request(),
                classification: None,
                response: None,
                tenant_id: None,
                app_id: None,
            }),
        )
        .await
        .expect("evaluation succeeds");

        assert!(!result.matched);
        assert!(result.decision.effects.is_empty());
    }

    #[tokio::test]
    async fn rejects_an_invalid_sample_request() {
        let error = evaluate_policy(
            State(test_state()),
            Json(PlaygroundEvaluationRequest {
                policy: tenant_policy(),
                headers: BTreeMap::new(),
                request: json!({ "model": "gpt-4.1-mini", "messages": [] }),
                classification: None,
                response: None,
                tenant_id: None,
                app_id: None,
            }),
        )
        .await
        .expect_err("empty messages are invalid");

        assert_eq!(error.status, StatusCode::BAD_REQUEST);
        assert_eq!(error.code, "invalid_request");
    }
}
