use std::collections::HashSet;

use super::*;

pub(super) fn provider_bearer(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<HeaderValue, ApiError> {
    state.managed_provider.as_ref().map_or_else(
        || authorization_from_headers(headers),
        |provider| Ok(provider.bearer.clone()),
    )
}

pub(super) fn ensure_approved_model(state: &AppState, model: &str) -> Result<(), ApiError> {
    if state.managed_provider.as_ref().is_some_and(|provider| {
        !provider
            .approved_models
            .iter()
            .any(|approved| approved == model)
    }) {
        return Err(ApiError::policy_denied(
            "model is not approved for managed credentials",
        ));
    }
    Ok(())
}

pub(super) fn prepare_request(
    state: &AppState,
    lifecycle: &mut RequestLifecycle,
    headers: &HeaderMap,
    body: &mut Value,
    applied: &mut HashSet<String>,
) -> Result<RelayRequest, ApiError> {
    let normalize = |body: &Value| {
        Ok::<_, ApiError>(
            ChatCompletionRequest::from_body(body)?
                .into_relay_request(RequestMetadata::from_headers(headers)),
        )
    };
    let mut request = normalize(body)?;
    for (phase, event) in [
        (PolicyPhase::BeforeInput, LifecyclePhase::BeforeInput),
        (PolicyPhase::BeforeModel, LifecyclePhase::BeforeModel),
    ] {
        lifecycle.record_phase(event);
        apply_policy_phase(
            state,
            lifecycle,
            PolicyPhaseInput {
                phase,
                headers,
                request: &request,
                request_body: body,
                response_body: None,
                applied: Some(applied),
            },
        )?;
        request = normalize(body)?;
    }
    Ok(request)
}

pub(super) async fn route_request(
    state: &AppState,
    lifecycle: &mut RequestLifecycle,
    headers: &HeaderMap,
    body: &mut Value,
    auth: &AuthContext,
    bearer: HeaderValue,
) -> Result<Option<RelayRequest>, ApiError> {
    let config = &state.routing;
    let shadow = config.mode == RoutingMode::Shadow;
    let scope = TenantScope::app(&auth.tenant_id, &auth.app_id);
    let requested_model = body["model"].clone();
    let mut simulation = RequestLifecycle::new();
    // Shadow runs the auto preflight on a private copy, not the mutated baseline.
    let candidate = body;
    candidate["model"] = Value::from("auto");
    let applied = &mut HashSet::new();
    let request = prepare_request(
        state,
        if shadow { &mut simulation } else { lifecycle },
        headers,
        candidate,
        applied,
    )?;
    let ctx = PolicyContext {
        headers,
        request: &request,
        request_body: candidate,
        response_body: None,
    };
    if candidate["stream"] == true {
        ensure_stream_allowed(state, &ctx, true)?;
    }
    let mut rule = None;
    let fallback;
    if config.classification_tenants.contains(&auth.tenant_id) {
        let start = std::time::Instant::now();
        let result = classification::classify(
            &state.openai,
            bearer,
            &config.classifier,
            std::time::Duration::from_millis(config.classification_timeout_ms),
            &ctx.request.messages,
        )
        .await;
        let elapsed = start.elapsed().as_millis();
        match result {
            Ok(result) => {
                lifecycle.record_event("classification.completed", serde_json::json!({"classification": result.classification, "duration_ms": elapsed, "usage_tokens": result.usage_tokens}));
                if result.classification.intent == Intent::Unknown {
                    fallback = "unknown_intent";
                } else {
                    fallback = "no_match";
                    rule = state
                        .policy_engine
                        .select_route(&ctx, Some(&scope), &result.classification)
                        .map_err(ApiError::policy_unavailable)?;
                }
            }
            Err(reason) => {
                lifecycle.record_event(
                    "classification.failed",
                    serde_json::json!({"reason": reason, "duration_ms": elapsed}),
                );
                fallback = "classifier_failed";
            }
        }
    } else {
        lifecycle.record_event(
            "classification.skipped",
            serde_json::json!({"reason":"not_permitted"}),
        );
        if shadow {
            return Ok(None);
        }
        fallback = "classification_not_permitted";
    }
    let route = config.suggest(rule, ctx.request_body, fallback).ok_or_else(|| {
        lifecycle.record_event("route.unavailable", serde_json::json!({"reason":"no_compatible_target", "classification_fallback":fallback}));
        ApiError::invalid_request("no compatible routing target")
    })?;
    ensure_approved_model(state, route.model)?;
    if let Some(deny) = check_resolved_model(&state.policy_engine, &ctx, Some(&scope), route.model)
        .map_err(ApiError::policy_unavailable)?
    {
        lifecycle.record_event(
            "route.denied",
            serde_json::json!({"suggested_model":route.model,"policy":deny.policy_name}),
        );
        return Err(ApiError::policy_denied(
            deny.deny_reason().unwrap_or("route denied"),
        ));
    }
    candidate["model"] = Value::from(route.model);
    let resolved = prepare_request(
        state,
        if shadow { &mut simulation } else { lifecycle },
        headers,
        candidate,
        applied,
    )?;
    if !config.accepts_resolved(&route, candidate) {
        return Err(ApiError::invalid_request(
            "resolved request exceeds model capabilities",
        ));
    }
    lifecycle.record_event("route.selected", serde_json::json!({
        "requested_model":requested_model, "suggestion":route,
        "actual_model":if shadow { requested_model.as_str().unwrap_or_default() } else { route.model }, "shadow":shadow
    }));
    Ok(Some(resolved))
}
