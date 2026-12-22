use axum::{
    Extension, Json,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header::AUTHORIZATION},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    api::stream,
    auth::AuthContext,
    classification::{self, Intent},
    domain::{
        Message, MessageContent, MessageRole, RelayOperation, RelayOptions, RelayRequest,
        RequestMetadata,
    },
    identity::TenantScope,
    lifecycle::{LifecyclePhase, RequestLifecycle},
    policy::{AugmentMode, PolicyContext, PolicyEffect, PolicyMessage, PolicyPhase},
    provider::openai_compatible::ProviderError,
    routing::{RoutingMode, check_resolved_model},
    state::AppState,
};

const GARDEN_REQUEST_ID_HEADER: &str = "x-garden-request-id";

fn provider_bearer(state: &AppState, headers: &HeaderMap) -> Result<HeaderValue, ApiError> {
    state.managed_provider.as_ref().map_or_else(
        || authorization_from_headers(headers),
        |provider| Ok(provider.bearer.clone()),
    )
}

fn ensure_approved_model(state: &AppState, model: &str) -> Result<(), ApiError> {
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

async fn route_request(
    state: &AppState,
    lifecycle: &mut RequestLifecycle,
    ctx: PolicyContext<'_>,
    auth: &AuthContext,
    bearer: HeaderValue,
) -> Result<Option<String>, ApiError> {
    let config = &state.routing;
    let shadow = config.mode == RoutingMode::Shadow;
    let scope = TenantScope::app(&auth.tenant_id, &auth.app_id);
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
    lifecycle.record_event("route.selected", serde_json::json!({
        "requested_model":ctx.request.model, "suggestion":route,
        "actual_model":if shadow { ctx.request.model.as_str() } else { route.model }, "shadow":shadow
    }));
    Ok(Some(route.model.to_owned()))
}

pub async fn chat_completions(
    State(state): State<AppState>,
    auth: Option<Extension<AuthContext>>,
    headers: HeaderMap,
    Json(mut body): Json<Value>,
) -> Result<Response, ApiError> {
    let mut lifecycle = RequestLifecycle::new();
    lifecycle.record_phase(LifecyclePhase::RequestReceived);

    let request = ChatCompletionRequest::from_body(&body)
        .map_err(|error| fail_lifecycle(&state, &mut lifecycle, error))?;

    lifecycle.record_phase(LifecyclePhase::BeforeInput);

    let streaming = request.stream.unwrap_or(false);
    let relay_request = request.into_relay_request(RequestMetadata::from_headers(&headers));
    lifecycle.set_relay_request(relay_request.clone());

    let mode = state.routing.mode;
    let routing_auth = if mode == RoutingMode::Off {
        None
    } else {
        Some(auth.as_ref().map(|auth| &auth.0).ok_or_else(|| {
            fail_lifecycle(
                &state,
                &mut lifecycle,
                ApiError::authentication("routing requires authenticated relay identity"),
            )
        })?)
    };
    if mode == RoutingMode::Shadow && relay_request.model == "auto" {
        return Err(fail_lifecycle(
            &state,
            &mut lifecycle,
            ApiError::invalid_request("shadow mode requires an explicit baseline model"),
        ));
    }
    let early_bearer = if mode != RoutingMode::Off {
        Some(
            provider_bearer(&state, &headers)
                .map_err(|error| fail_lifecycle(&state, &mut lifecycle, error))?,
        )
    } else {
        None
    };
    let auto = mode == RoutingMode::Active && relay_request.model == "auto";

    apply_policy_phase(
        &state,
        &mut lifecycle,
        PolicyPhaseInput {
            phase: PolicyPhase::BeforeInput,
            headers: &headers,
            request: &relay_request,
            request_body: &mut body,
            response_body: None,
            can_mutate_request: true,
        },
    )
    .map_err(|error| fail_lifecycle(&state, &mut lifecycle, error))?;

    let relay_request = ChatCompletionRequest::from_body(&body)
        .map_err(|error| fail_lifecycle(&state, &mut lifecycle, error))?
        .into_relay_request(relay_request.metadata);
    lifecycle.record_phase(LifecyclePhase::BeforeModel);

    apply_policy_phase(
        &state,
        &mut lifecycle,
        PolicyPhaseInput {
            phase: PolicyPhase::BeforeModel,
            headers: &headers,
            request: &relay_request,
            request_body: &mut body,
            response_body: None,
            can_mutate_request: true,
        },
    )
    .map_err(|error| fail_lifecycle(&state, &mut lifecycle, error))?;

    let mut relay_request = ChatCompletionRequest::from_body(&body)
        .map_err(|error| fail_lifecycle(&state, &mut lifecycle, error))?
        .into_relay_request(relay_request.metadata);
    if !auto {
        ensure_approved_model(&state, &relay_request.model)
            .map_err(|error| fail_lifecycle(&state, &mut lifecycle, error))?;
    }
    let authorization = early_bearer
        .map_or_else(|| provider_bearer(&state, &headers), Ok)
        .map_err(|error| fail_lifecycle(&state, &mut lifecycle, error))?;
    let ctx = PolicyContext {
        headers: &headers,
        request: &relay_request,
        request_body: &body,
        response_body: None,
    };
    if streaming {
        ensure_stream_allowed(&state, &ctx, auto)
            .map_err(|error| fail_lifecycle(&state, &mut lifecycle, error))?;
    }
    if let Some(auth) = routing_auth
        && (auto || mode == RoutingMode::Shadow)
    {
        let route = route_request(&state, &mut lifecycle, ctx, auth, authorization.clone()).await;
        match route {
            Ok(Some(model)) if auto => {
                body["model"] = Value::from(model.as_str());
                relay_request.model = model;
            }
            Err(error) if auto => return Err(fail_lifecycle(&state, &mut lifecycle, error)),
            Err(error) => lifecycle.record_event(
                "route.shadow_failed",
                serde_json::json!({"code": error.code, "actual_model": relay_request.model}),
            ),
            _ => {}
        }
    }

    lifecycle.record_phase(LifecyclePhase::ProviderCall);
    lifecycle.record_event(
        "provider_call_started",
        serde_json::json!({ "provider": "openai_compatible" }),
    );
    let mut provider_response = if streaming {
        let upstream = state
            .openai
            .start_stream(authorization, &body)
            .await
            .map_err(|error| fail_lifecycle(&state, &mut lifecycle, ApiError::provider(error)))?;
        if upstream.status().is_success() {
            let sse = upstream
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|content_type| {
                    content_type
                        .split(';')
                        .next()
                        .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/event-stream"))
                });
            if !sse {
                return Err(fail_lifecycle(
                    &state,
                    &mut lifecycle,
                    ApiError::provider(ProviderError {
                        status: StatusCode::BAD_GATEWAY,
                        message: "upstream did not return an event stream".into(),
                    }),
                ));
            }
            ensure_stream_allowed(
                &state,
                &PolicyContext {
                    headers: &headers,
                    request: &relay_request,
                    request_body: &body,
                    response_body: None,
                },
                false,
            )
            .map_err(|error| fail_lifecycle(&state, &mut lifecycle, error))?;
            lifecycle.record_event("stream_started", serde_json::json!({}));
            let headers = request_id_headers(lifecycle.request_id());
            let idle = state.stream_idle_timeout;
            return Ok(stream::relay(upstream, state, lifecycle, headers, idle));
        }
        state.openai.read_stream_error(upstream).await
    } else {
        state.openai.chat_completions(authorization, &body).await
    }
    .map_err(|error| fail_lifecycle(&state, &mut lifecycle, ApiError::provider(error)))?;
    lifecycle.record_event(
        "provider_call_completed",
        serde_json::json!({ "status_code": provider_response.status.as_u16() }),
    );

    lifecycle.record_phase(LifecyclePhase::AfterModel);
    apply_policy_phase(
        &state,
        &mut lifecycle,
        PolicyPhaseInput {
            phase: PolicyPhase::AfterModel,
            headers: &headers,
            request: &relay_request,
            request_body: &mut body,
            response_body: Some(&mut provider_response.body),
            can_mutate_request: false,
        },
    )
    .map_err(|error| fail_lifecycle(&state, &mut lifecycle, error))?;

    lifecycle.record_phase(LifecyclePhase::BeforeResponse);
    apply_policy_phase(
        &state,
        &mut lifecycle,
        PolicyPhaseInput {
            phase: PolicyPhase::BeforeResponse,
            headers: &headers,
            request: &relay_request,
            request_body: &mut body,
            response_body: Some(&mut provider_response.body),
            can_mutate_request: false,
        },
    )
    .map_err(|error| fail_lifecycle(&state, &mut lifecycle, error))?;

    lifecycle.record_success(provider_response.status);
    lifecycle.record_phase(LifecyclePhase::ResponseSent);
    lifecycle.emit_tracing_events();
    state.save_lifecycle(lifecycle.snapshot());

    Ok((
        provider_response.status,
        request_id_headers(lifecycle.request_id()),
        Json(provider_response.body),
    )
        .into_response())
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatCompletionRequest {
    pub model: String,
    pub messages: Vec<ChatCompletionMessage>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub stream: Option<bool>,
    pub metadata: Option<Value>,
}

impl ChatCompletionRequest {
    pub(crate) fn from_body(body: &Value) -> Result<Self, ApiError> {
        let request: Self = serde_json::from_value(body.clone())
            .map_err(|error| ApiError::invalid_request(format!("invalid request body: {error}")))?;
        if request.model.trim().is_empty() {
            return Err(ApiError::invalid_request("model must not be empty"));
        }
        if request.messages.is_empty() {
            return Err(ApiError::invalid_request(
                "messages must contain at least one item",
            ));
        }
        Ok(request)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatCompletionMessage {
    pub role: ChatCompletionRole,
    #[serde(default)]
    pub content: Option<MessageContent>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatCompletionRole {
    System,
    Developer,
    User,
    Assistant,
    Tool,
}

impl From<ChatCompletionRequest> for RelayRequest {
    fn from(request: ChatCompletionRequest) -> Self {
        request.into_relay_request(RequestMetadata::default())
    }
}

impl ChatCompletionRequest {
    pub(crate) fn into_relay_request(self, mut metadata: RequestMetadata) -> RelayRequest {
        metadata.provider_metadata = self.metadata;

        RelayRequest {
            operation: RelayOperation::ChatCompletion,
            model: self.model,
            messages: self
                .messages
                .into_iter()
                .map(|message| Message {
                    role: message.role.into(),
                    content: message.content.unwrap_or(MessageContent::Empty),
                })
                .collect(),
            options: RelayOptions {
                max_tokens: self.max_tokens,
                temperature: self.temperature,
            },
            metadata,
        }
    }
}

impl RequestMetadata {
    pub(crate) fn from_headers(headers: &HeaderMap) -> Self {
        Self {
            tenant_id: header_to_string(headers, "x-garden-tenant"),
            app_id: header_to_string(headers, "x-garden-app"),
            user_id: header_to_string(headers, "x-garden-user"),
            provider_metadata: None,
        }
    }
}

impl From<ChatCompletionRole> for MessageRole {
    fn from(role: ChatCompletionRole) -> Self {
        match role {
            ChatCompletionRole::System => Self::System,
            ChatCompletionRole::Developer => Self::Developer,
            ChatCompletionRole::User => Self::User,
            ChatCompletionRole::Assistant => Self::Assistant,
            ChatCompletionRole::Tool => Self::Tool,
        }
    }
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
    request_id: Option<String>,
}

impl ApiError {
    fn policy_unavailable(error: anyhow::Error) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "policy_unavailable",
            message: error.to_string(),
            request_id: None,
        }
    }

    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    fn invalid_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: "invalid_request_error",
            message: message.into(),
            request_id: None,
        }
    }

    fn authentication(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            code: "authentication_error",
            message: message.into(),
            request_id: None,
        }
    }

    fn provider(error: ProviderError) -> Self {
        Self {
            status: error.status,
            code: "provider_error",
            message: error.message,
            request_id: None,
        }
    }

    fn policy_denied(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            code: "policy_denied",
            message: message.into(),
            request_id: None,
        }
    }

    fn with_request_id(mut self, request_id: impl Into<String>) -> Self {
        self.request_id = Some(request_id.into());
        self
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = Json(OpenAiErrorResponse {
            error: OpenAiError {
                message: self.message,
                r#type: self.code,
                code: self.code,
            },
        });

        let headers = self
            .request_id
            .as_deref()
            .map(request_id_headers)
            .unwrap_or_default();

        (self.status, headers, body).into_response()
    }
}

#[derive(Debug, Serialize)]
struct OpenAiErrorResponse {
    error: OpenAiError,
}

#[derive(Debug, Serialize)]
struct OpenAiError {
    message: String,
    #[serde(rename = "type")]
    r#type: &'static str,
    code: &'static str,
}

fn header_to_string(headers: &HeaderMap, name: &'static str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned)
}

fn authorization_from_headers(headers: &HeaderMap) -> Result<HeaderValue, ApiError> {
    headers.get(AUTHORIZATION).cloned().ok_or_else(|| {
        ApiError::authentication(
            "Authorization header is required; Garden Relay forwards provider keys and does not store them",
        )
    })
}

fn ensure_stream_allowed(
    state: &AppState,
    ctx: &PolicyContext<'_>,
    auto: bool,
) -> Result<(), ApiError> {
    let scope = policy_scope(ctx.request);
    if state
        .policy_engine
        .blocks_stream(ctx, scope.as_ref(), auto)
        .map_err(ApiError::policy_unavailable)?
    {
        return Err(ApiError::invalid_request(
            "a response policy requires a non-streaming request; retry with stream: false",
        ));
    }
    Ok(())
}

fn policy_scope(request: &RelayRequest) -> Option<TenantScope> {
    let tenant = request.metadata.tenant_id.as_deref()?;
    Some(match request.metadata.app_id.as_deref() {
        Some(app) => TenantScope::app(tenant, app),
        None => TenantScope::tenant(tenant),
    })
}

fn apply_policy_phase(
    state: &AppState,
    lifecycle: &mut RequestLifecycle,
    mut input: PolicyPhaseInput<'_>,
) -> Result<(), ApiError> {
    let ctx = PolicyContext {
        headers: input.headers,
        request: input.request,
        request_body: &*input.request_body,
        response_body: input.response_body.as_deref(),
    };

    let scope = policy_scope(input.request);
    for decision in state
        .policy_engine
        .evaluate_scoped(input.phase, &ctx, scope.as_ref())
        .map_err(ApiError::policy_unavailable)?
    {
        lifecycle.record_event(
            "policy.evaluated",
            serde_json::json!({
                "policy": decision.policy_name,
                "phase": decision.phase,
                "matched": decision.matched,
            }),
        );

        if decision.matched {
            for effect in &decision.effects {
                apply_policy_effect(
                    lifecycle,
                    &decision.policy_name,
                    effect,
                    &mut *input.request_body,
                    input.response_body.as_deref_mut(),
                    input.can_mutate_request,
                )?;
            }
        }

        if let Some(reason) = decision.deny_reason() {
            return Err(ApiError::policy_denied(reason));
        }
    }

    Ok(())
}

struct PolicyPhaseInput<'a> {
    phase: PolicyPhase,
    headers: &'a HeaderMap,
    request: &'a RelayRequest,
    request_body: &'a mut Value,
    response_body: Option<&'a mut Value>,
    can_mutate_request: bool,
}

fn apply_policy_effect(
    lifecycle: &mut RequestLifecycle,
    policy_name: &str,
    effect: &PolicyEffect,
    request_body: &mut Value,
    response_body: Option<&mut Value>,
    can_mutate_request: bool,
) -> Result<(), ApiError> {
    match effect {
        PolicyEffect::Route { .. } => {
            return Err(ApiError {
                status: StatusCode::SERVICE_UNAVAILABLE,
                code: "policy_unavailable",
                message: "route effect is not an enforcement action".into(),
                request_id: None,
            });
        }
        PolicyEffect::Deny { reason } => {
            lifecycle.record_event(
                "policy.effect.applied",
                serde_json::json!({
                    "policy": policy_name,
                    "effect": "deny",
                    "reason": reason,
                }),
            );
        }
        PolicyEffect::Log { level, message } => {
            lifecycle.record_event(
                "policy.effect.applied",
                serde_json::json!({
                    "policy": policy_name,
                    "effect": "log",
                    "level": level,
                    "message": message,
                }),
            );
            tracing::info!(policy = policy_name, level = ?level, message = %message, "policy log");
        }
        PolicyEffect::DisableTools { tools } => {
            if !can_mutate_request {
                lifecycle.record_event(
                    "policy.effect.skipped",
                    serde_json::json!({
                        "policy": policy_name,
                        "effect": "disable_tools",
                        "reason": "request mutation is only available before provider forwarding",
                    }),
                );
                return Ok(());
            }

            let removed = disable_tools(request_body, tools);
            lifecycle.record_event(
                "policy.effect.applied",
                serde_json::json!({
                    "policy": policy_name,
                    "effect": "disable_tools",
                    "tools": tools,
                    "removed": removed,
                }),
            );
        }
        PolicyEffect::Augment { mode, messages } => {
            let changed = if can_mutate_request {
                apply_message_augmentation(request_body, *mode, messages)?
            } else if let Some(response_body) = response_body {
                apply_response_content_augmentation(response_body, *mode, messages)?
            } else {
                lifecycle.record_event(
                    "policy.effect.skipped",
                    serde_json::json!({
                        "policy": policy_name,
                        "effect": "augment",
                        "reason": "no mutable request or response body is available in this phase",
                    }),
                );
                return Ok(());
            };
            lifecycle.record_event(
                "policy.effect.applied",
                serde_json::json!({
                    "policy": policy_name,
                    "effect": "augment",
                    "mode": mode,
                    "messages_changed": changed,
                }),
            );
        }
    }

    Ok(())
}

fn disable_tools(request_body: &mut Value, disabled_tools: &[String]) -> usize {
    let Some(tools) = request_body.get_mut("tools").and_then(Value::as_array_mut) else {
        return 0;
    };

    let before = tools.len();
    tools.retain(|tool| {
        let Some(name) = tool.pointer("/function/name").and_then(Value::as_str) else {
            return true;
        };
        !disabled_tools.iter().any(|disabled| disabled == name)
    });
    before - tools.len()
}

fn apply_message_augmentation(
    request_body: &mut Value,
    mode: AugmentMode,
    messages: &[PolicyMessage],
) -> Result<usize, ApiError> {
    let Some(existing_messages) = request_body
        .get_mut("messages")
        .and_then(Value::as_array_mut)
    else {
        return Err(ApiError::invalid_request(
            "cannot apply augment effect because request messages is not an array",
        ));
    };

    let policy_messages = messages
        .iter()
        .map(|message| {
            serde_json::json!({
                "role": message.role,
                "content": message.content,
            })
        })
        .collect::<Vec<_>>();

    match mode {
        AugmentMode::Append => {
            existing_messages.extend(policy_messages);
        }
        AugmentMode::Prepend => {
            let current_messages = std::mem::take(existing_messages);
            existing_messages.extend(policy_messages);
            existing_messages.extend(current_messages);
        }
        AugmentMode::Replace => {
            *existing_messages = policy_messages;
        }
    }

    Ok(messages.len())
}

fn apply_response_content_augmentation(
    response_body: &mut Value,
    mode: AugmentMode,
    messages: &[PolicyMessage],
) -> Result<usize, ApiError> {
    let replacement_text = messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let Some(choices) = response_body
        .get_mut("choices")
        .and_then(Value::as_array_mut)
    else {
        return Err(ApiError::invalid_request(
            "cannot apply augment effect because response choices is not an array",
        ));
    };

    let mut changed = 0;
    for choice in choices {
        let Some(message) = choice.get_mut("message").and_then(Value::as_object_mut) else {
            continue;
        };
        let existing_content = message
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let content = match mode {
            AugmentMode::Append if existing_content.is_empty() => replacement_text.clone(),
            AugmentMode::Append if replacement_text.is_empty() => existing_content.to_owned(),
            AugmentMode::Append => format!("{existing_content}\n{replacement_text}"),
            AugmentMode::Prepend if existing_content.is_empty() => replacement_text.clone(),
            AugmentMode::Prepend if replacement_text.is_empty() => existing_content.to_owned(),
            AugmentMode::Prepend => format!("{replacement_text}\n{existing_content}"),
            AugmentMode::Replace => replacement_text.clone(),
        };
        message.insert("content".to_owned(), Value::String(content));
        changed += 1;
    }

    Ok(changed)
}

#[cfg(test)]
fn append_messages(
    request_body: &mut Value,
    messages: &[PolicyMessage],
) -> Result<usize, ApiError> {
    apply_message_augmentation(request_body, AugmentMode::Append, messages)
}

#[cfg(test)]
fn prepend_messages(
    request_body: &mut Value,
    messages: &[PolicyMessage],
) -> Result<usize, ApiError> {
    apply_message_augmentation(request_body, AugmentMode::Prepend, messages)
}

#[cfg(test)]
fn replace_messages(
    request_body: &mut Value,
    messages: &[PolicyMessage],
) -> Result<usize, ApiError> {
    apply_message_augmentation(request_body, AugmentMode::Replace, messages)
}

fn fail_lifecycle(state: &AppState, lifecycle: &mut RequestLifecycle, error: ApiError) -> ApiError {
    lifecycle.record_failure(error.status, error.code);
    lifecycle.emit_tracing_events();
    state.save_lifecycle(lifecycle.snapshot());
    error.with_request_id(lifecycle.request_id().to_owned())
}

fn request_id_headers(request_id: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Ok(value) = HeaderValue::from_str(request_id) {
        headers.insert(GARDEN_REQUEST_ID_HEADER, value);
    }
    headers
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderMap;
    use serde_json::json;

    use super::*;
    use crate::policy::{
        PolicyEngine, StaticAction, StaticCondition, StaticEffect, StaticEffectKind, StaticPolicy,
    };
    use crate::provider::openai_compatible::OpenAiCompatibleClient;

    #[tokio::test]
    async fn rejects_missing_authorization_without_storing_provider_keys() {
        let state = test_app_state();
        let request = json!({
            "model": "gpt-4.1-mini",
            "messages": [{ "role": "user", "content": "hello relay" }]
        });

        let error = chat_completions(State(state.clone()), None, HeaderMap::new(), Json(request))
            .await
            .expect_err("missing auth should be rejected");

        assert_eq!(error.status, StatusCode::UNAUTHORIZED);
        assert_eq!(error.code, "authentication_error");
        let request_id = error.request_id.expect("request id");
        let snapshot = state
            .lifecycle_store
            .get(&request_id)
            .expect("stored lifecycle snapshot");

        assert_eq!(snapshot.request_id, request_id);
        assert!(matches!(
            snapshot.outcome,
            Some(crate::lifecycle::LifecycleOutcome::Failed {
                status_code: 401,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn rejects_streaming_when_response_policy_needs_output() {
        let policy: StaticPolicy = serde_json::from_value(json!({
            "name":"check_output", "phase":"before_response", "if":{"response_contains":"sensitive"}, "then":{"effect":"deny"}
        })).unwrap();
        let state = AppState::new(
            OpenAiCompatibleClient::new("http://127.0.0.1:1".into()),
            Default::default(),
            PolicyEngine::from_policies(vec![policy]),
        );
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer example"));
        let request = json!({
            "model": "gpt-4.1-mini",
            "messages": [{ "role": "user", "content": "hello relay" }],
            "stream": true
        });

        let error = chat_completions(State(state.clone()), None, headers, Json(request))
            .await
            .expect_err("streaming should be rejected");
        assert_eq!(error.status, StatusCode::BAD_REQUEST);
        assert!(error.message().contains("stream: false"));
        let snapshot = state
            .lifecycle_store
            .get(error.request_id.as_deref().unwrap())
            .unwrap();
        assert!(
            !snapshot
                .events
                .iter()
                .any(|event| event.name == "provider_call_started")
        );
    }

    #[tokio::test]
    async fn applies_policy_denies_before_provider_forwarding() {
        let policy_engine = PolicyEngine::from_policies(vec![StaticPolicy {
            name: "require_tenant".to_owned(),
            phase: PolicyPhase::BeforeModel,
            condition: StaticCondition {
                missing_header: Some("x-garden-tenant".to_owned()),
                ..StaticCondition::default()
            },
            action: deny_action(Some("Tenant header required.")),
        }]);
        let state = AppState::new(
            OpenAiCompatibleClient::new("http://127.0.0.1:1".to_owned()),
            Default::default(),
            policy_engine,
        );
        let request = json!({
            "model": "gpt-4.1-mini",
            "messages": [{ "role": "user", "content": "hello relay" }]
        });

        let error = chat_completions(State(state.clone()), None, HeaderMap::new(), Json(request))
            .await
            .expect_err("policy should deny request");

        assert_eq!(error.status, StatusCode::FORBIDDEN);
        assert_eq!(error.code, "policy_denied");
        let request_id = error.request_id.expect("request id");
        let snapshot = state
            .lifecycle_store
            .get(&request_id)
            .expect("stored lifecycle snapshot");

        assert!(
            snapshot
                .events
                .iter()
                .any(|event| event.name == "policy.effect.applied")
        );
    }

    #[tokio::test]
    async fn unavailable_policy_engine_blocks_forwarding() {
        let state = test_app_state();
        state.policy_engine.poison_for_test();
        let error = chat_completions(
            State(state),
            None,
            HeaderMap::new(),
            Json(json!({
                "model":"example", "messages":[{"role":"user","content":"hello"}]
            })),
        )
        .await
        .unwrap_err();
        assert_eq!(error.status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn later_conditions_see_mutated_messages() {
        let engine = PolicyEngine::from_policies(serde_json::from_value(json!([
            {"name":"augment", "phase":"before_input", "if":{"always":true},
             "then":{"effect":"augment", "mode":"append", "messages":[{"role":"user","content":"added"}]}},
            {"name":"deny", "phase":"before_model", "if":{"input_contains":"added",
             "request_json_equals":{"pointer":"/custom","value":true}}, "then":{"effect":"deny"}}
        ])).unwrap());
        let state = AppState::new(
            OpenAiCompatibleClient::new("http://127.0.0.1:1".into()),
            Default::default(),
            engine,
        );
        let error = chat_completions(
            State(state),
            None,
            HeaderMap::new(),
            Json(json!({
                "model":"example", "messages":[{"role":"user","content":"original"}], "custom":true
            })),
        )
        .await
        .unwrap_err();
        assert_eq!(error.status, StatusCode::FORBIDDEN);
    }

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
                        Json(json!({"model":model}))
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client =
            OpenAiCompatibleClient::new(format!("http://{}", listener.local_addr().unwrap()));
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
            let rule: StaticPolicy = serde_json::from_value(json!({"name":"debug", "phase":"before_model", "if":{"intent":"debugging"}, "then":{"effect":"route","model":"target"}})).unwrap();
            let mut rules = vec![rule];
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
            state.routing = serde_yaml::from_str(&format!("mode: {mode}\nclassifier: {classifier}\nclassification_timeout_ms: {timeout}\nclassification_tenants: [tenant]\ndefault: default\nmodels:\n  target: {{id: chosen, context_window: 4096}}\n  default: {{id: fallback, context_window: 4096}}\n")).unwrap();
            let mut headers = HeaderMap::new();
            headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer caller"));
            headers.insert("x-garden-tenant", HeaderValue::from_static("tenant"));
            let result = chat_completions(
                State(state),
                Some(axum::Extension(crate::auth::AuthContext {
                    key_id: "key".into(),
                    tenant_id: "tenant".into(),
                    app_id: "app".into(),
                })),
                headers,
                Json(json!({"model":model,"messages":[{"role":"user","content":"debug"}]})),
            )
            .await;
            let status = result.map_or_else(|error| error.status, |response| response.status());
            assert_eq!(status.as_u16(), expected_status);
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
        let client =
            OpenAiCompatibleClient::new(format!("http://{}", listener.local_addr().unwrap()));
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

    #[test]
    fn disable_tools_removes_matching_openai_tools() {
        let mut body = json!({
            "tools": [
                { "type": "function", "function": { "name": "delete_file" } },
                { "type": "function", "function": { "name": "read_file" } }
            ]
        });

        let removed = disable_tools(&mut body, &[String::from("delete_file")]);

        assert_eq!(removed, 1);
        assert_eq!(body["tools"].as_array().unwrap().len(), 1);
        assert_eq!(body["tools"][0]["function"]["name"], "read_file");
    }

    #[test]
    fn append_messages_adds_policy_messages() {
        let mut body = json!({
            "messages": [{ "role": "user", "content": "hello" }]
        });

        let added = append_messages(
            &mut body,
            &[PolicyMessage {
                role: "system".to_owned(),
                content: "Follow tenant policy.".to_owned(),
            }],
        )
        .expect("append message");

        assert_eq!(added, 1);
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["messages"][1]["role"], "system");
    }

    #[test]
    fn prepend_messages_adds_policy_messages_before_existing_messages() {
        let mut body = json!({
            "messages": [{ "role": "user", "content": "hello" }]
        });

        let changed = prepend_messages(
            &mut body,
            &[PolicyMessage {
                role: "system".to_owned(),
                content: "Read this first.".to_owned(),
            }],
        )
        .expect("prepend message");

        assert_eq!(changed, 1);
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["role"], "user");
    }

    #[test]
    fn replace_messages_replaces_existing_messages() {
        let mut body = json!({
            "messages": [{ "role": "user", "content": "hello" }]
        });

        let changed = replace_messages(
            &mut body,
            &[PolicyMessage {
                role: "developer".to_owned(),
                content: "Use this request instead.".to_owned(),
            }],
        )
        .expect("replace messages");

        assert_eq!(changed, 1);
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
        assert_eq!(body["messages"][0]["role"], "developer");
    }

    #[test]
    fn replace_response_content_replaces_model_output() {
        let mut response = json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": "original model answer"
                }
            }]
        });

        let changed = apply_response_content_augmentation(
            &mut response,
            AugmentMode::Replace,
            &[PolicyMessage {
                role: "assistant".to_owned(),
                content: "policy replacement".to_owned(),
            }],
        )
        .expect("replace response");

        assert_eq!(changed, 1);
        assert_eq!(
            response["choices"][0]["message"]["content"],
            "policy replacement"
        );
    }

    #[test]
    fn prepend_response_content_adds_text_before_model_output() {
        let mut response = json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": "original model answer"
                }
            }]
        });

        apply_response_content_augmentation(
            &mut response,
            AugmentMode::Prepend,
            &[PolicyMessage {
                role: "assistant".to_owned(),
                content: "policy prefix".to_owned(),
            }],
        )
        .expect("prepend response");

        assert_eq!(
            response["choices"][0]["message"]["content"],
            "policy prefix\noriginal model answer"
        );
    }

    #[test]
    fn garden_headers_become_request_metadata() {
        let mut headers = HeaderMap::new();
        headers.insert("x-garden-tenant", "tenant_123".parse().unwrap());
        headers.insert("x-garden-app", "support_bot".parse().unwrap());
        headers.insert("x-garden-user", "user_456".parse().unwrap());

        let metadata = RequestMetadata::from_headers(&headers);

        assert_eq!(metadata.tenant_id.as_deref(), Some("tenant_123"));
        assert_eq!(metadata.app_id.as_deref(), Some("support_bot"));
        assert_eq!(metadata.user_id.as_deref(), Some("user_456"));
    }

    #[test]
    fn authorization_header_is_passed_through() {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, "Bearer sk-test".parse().unwrap());

        let authorization = authorization_from_headers(&headers).expect("authorization header");

        assert_eq!(authorization, "Bearer sk-test");
    }

    #[test]
    fn request_body_preserves_openai_params_for_forwarding() {
        let body = json!({
            "model": "gpt-4.1-mini",
            "messages": [{ "role": "user", "content": "hello relay" }],
            "response_format": { "type": "json_object" }
        });

        let request = ChatCompletionRequest::from_body(&body).expect("valid chat request");
        let relay_request = request.into_relay_request(RequestMetadata::default());

        assert_eq!(relay_request.model, "gpt-4.1-mini");
        assert_eq!(body["response_format"]["type"], "json_object");
    }

    #[test]
    fn request_id_header_is_returned_with_lifecycle_errors() {
        let response = ApiError::invalid_request("bad request")
            .with_request_id("request-123")
            .into_response();

        assert_eq!(
            response.headers().get(GARDEN_REQUEST_ID_HEADER).unwrap(),
            "request-123"
        );
    }

    fn test_app_state() -> AppState {
        AppState::new(
            OpenAiCompatibleClient::new("http://127.0.0.1:1".to_owned()),
            Default::default(),
            PolicyEngine::default(),
        )
    }

    fn deny_action(reason: Option<&str>) -> StaticAction {
        StaticAction::Single(StaticEffect {
            effect: StaticEffectKind::Deny,
            model: None,
            reason: reason.map(ToOwned::to_owned),
            level: None,
            message: None,
            tools: None,
            mode: None,
            messages: None,
        })
    }
}
