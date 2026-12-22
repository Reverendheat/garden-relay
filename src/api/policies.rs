use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};
use serde::Serialize;

use crate::{
    policy::{ScopedPolicy, StaticPolicy},
    state::AppState,
};

pub async fn list_policies(State(state): State<AppState>) -> Json<Vec<StaticPolicy>> {
    Json(state.policy_engine.list_policies())
}

pub async fn upsert_policy(
    State(state): State<AppState>,
    Json(policy): Json<StaticPolicy>,
) -> Result<(StatusCode, Json<StaticPolicy>), PolicyApiError> {
    state
        .routing
        .validate_policy(&policy)
        .map_err(PolicyApiError::bad_request)?;
    let saved = state
        .storage
        .save_scoped_policy(&ScopedPolicy::global(policy.clone()))
        .map_err(PolicyApiError::internal)?;
    state
        .policy_engine
        .add_scoped_policy(saved)
        .map_err(PolicyApiError::internal)?;

    Ok((StatusCode::CREATED, Json(policy)))
}

#[derive(Debug, serde::Deserialize)]
pub struct ScopedPolicyInput {
    pub policy_id: Option<String>,
    pub tenant_id: Option<String>,
    pub app_id: Option<String>,
    pub policy: StaticPolicy,
}

pub async fn list_scoped_policies(
    State(state): State<AppState>,
) -> Result<Json<Vec<ScopedPolicy>>, PolicyApiError> {
    Ok(Json(
        state
            .storage
            .list_scoped_policies()
            .map_err(PolicyApiError::internal)?,
    ))
}

pub async fn upsert_scoped_policy(
    State(state): State<AppState>,
    Json(input): Json<ScopedPolicyInput>,
) -> Result<(StatusCode, Json<ScopedPolicy>), PolicyApiError> {
    let policy = ScopedPolicy {
        policy_id: input
            .policy_id
            .unwrap_or_else(|| format!("policy_{}", uuid::Uuid::new_v4().simple())),
        tenant_id: input.tenant_id,
        app_id: input.app_id,
        policy: input.policy,
    };
    state
        .routing
        .validate_policy(&policy.policy)
        .map_err(PolicyApiError::bad_request)?;
    let policy = state
        .storage
        .save_scoped_policy(&policy)
        .map_err(PolicyApiError::bad_request)?;
    state
        .policy_engine
        .add_scoped_policy(policy.clone())
        .map_err(PolicyApiError::bad_request)?;
    Ok((StatusCode::CREATED, Json(policy)))
}

#[derive(Debug)]
pub struct PolicyApiError {
    status: StatusCode,
    error: &'static str,
    message: String,
}

impl PolicyApiError {
    fn bad_request(error: anyhow::Error) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            error: "invalid_policy",
            message: error.to_string(),
        }
    }

    fn internal(error: anyhow::Error) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            error: "storage_error",
            message: error.to_string(),
        }
    }
}

impl IntoResponse for PolicyApiError {
    fn into_response(self) -> axum::response::Response {
        (
            self.status,
            Json(PolicyApiErrorBody {
                error: self.error,
                message: self.message,
            }),
        )
            .into_response()
    }
}

#[derive(Debug, Serialize)]
struct PolicyApiErrorBody {
    error: &'static str,
    message: String,
}

#[cfg(test)]
mod tests {
    use axum::extract::State;

    use crate::{
        policy::{
            PolicyEngine, PolicyPhase, StaticAction, StaticCondition, StaticEffect,
            StaticEffectKind,
        },
        provider::openai_compatible::OpenAiCompatibleClient,
        state::{AppState, LifecycleStore},
    };

    use super::*;

    #[tokio::test]
    async fn upsert_policy_adds_policy_to_running_state() {
        let state = AppState::new(
            OpenAiCompatibleClient::new("http://127.0.0.1:1".to_owned()),
            LifecycleStore::default(),
            PolicyEngine::default(),
        );
        let policy = tenant_policy();

        let (_, Json(created)) = upsert_policy(State(state.clone()), Json(policy))
            .await
            .expect("policy created");
        let Json(policies) = list_policies(State(state)).await;

        assert_eq!(created.name, "require_tenant");
        assert_eq!(policies.len(), 1);
        assert_eq!(policies[0].name, "require_tenant");
    }

    #[tokio::test]
    async fn moving_and_renaming_a_policy_replaces_its_persisted_id() {
        let state = AppState::new(
            OpenAiCompatibleClient::new("http://127.0.0.1:1".into()),
            LifecycleStore::default(),
            PolicyEngine::default(),
        );
        let _ = upsert_policy(State(state.clone()), Json(tenant_policy()))
            .await
            .unwrap();
        let id = state
            .storage
            .list_scoped_policies()
            .unwrap()
            .remove(0)
            .policy_id;
        let tenant = state.storage.create_tenant("new scope").unwrap();
        for policy_id in [Some(id.clone()), None] {
            let (_, Json(saved)) = upsert_scoped_policy(
                State(state.clone()),
                Json(ScopedPolicyInput {
                    policy_id,
                    tenant_id: Some(tenant.id.clone()),
                    app_id: None,
                    policy: StaticPolicy {
                        name: "renamed".into(),
                        ..tenant_policy()
                    },
                }),
            )
            .await
            .unwrap();
            assert_eq!(saved.policy_id, id);
        }
        let stored = state.storage.list_scoped_policies().unwrap();
        assert_eq!(stored.len(), 1);
        for engine in [
            state.policy_engine.clone(),
            PolicyEngine::from_scoped_policies(stored),
        ] {
            assert!(engine.list_policies().is_empty());
            let headers = axum::http::HeaderMap::new();
            let body = serde_json::json!({"model":"example", "messages":[{"role":"user","content":"hello"}]});
            let request = super::super::openai::ChatCompletionRequest::from_body(&body)
                .unwrap()
                .into();
            let ctx = crate::policy::PolicyContext {
                headers: &headers,
                request: &request,
                request_body: &body,
                response_body: None,
            };
            let decisions = engine
                .evaluate_scoped(
                    PolicyPhase::BeforeModel,
                    &ctx,
                    Some(&crate::identity::TenantScope::tenant(&tenant.id)),
                )
                .unwrap();
            assert_eq!(decisions.len(), 1);
            assert_eq!(decisions[0].policy_name, "renamed");
        }
    }

    #[tokio::test]
    async fn rejects_invalid_policy() {
        let state = AppState::new(
            OpenAiCompatibleClient::new("http://127.0.0.1:1".to_owned()),
            LifecycleStore::default(),
            PolicyEngine::default(),
        );
        let policy = StaticPolicy {
            name: String::new(),
            ..tenant_policy()
        };

        let error = upsert_policy(State(state), Json(policy))
            .await
            .expect_err("invalid policy");

        assert_eq!(error.status, StatusCode::BAD_REQUEST);
    }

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
}
