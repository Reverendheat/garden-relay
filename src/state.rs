use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    auth::{AuthMode, AuthService},
    config::Config,
    lifecycle::LifecycleSnapshot,
    policy::PolicyEngine,
    provider::openai_compatible::OpenAiCompatibleClient,
    routing::RoutingConfig,
    storage::Storage,
};

#[derive(Clone)]
pub struct AppState {
    pub openai: OpenAiCompatibleClient,
    pub lifecycle_store: LifecycleStore,
    pub policy_engine: PolicyEngine,
    pub storage: Storage,
    pub auth: AuthService,
    pub auth_mode: AuthMode,
    pub session_cookie_secure: bool,
    pub managed_provider: Option<ManagedProvider>,
    pub routing: RoutingConfig,
    pub stream_idle_timeout: std::time::Duration,
    capture_content: bool,
    retention_seconds: Option<i64>,
}

#[derive(Clone)]
pub struct ManagedProvider {
    pub bearer: axum::http::HeaderValue,
    pub approved_models: Vec<String>,
}

impl AppState {
    pub fn from_config(config: &Config) -> anyhow::Result<Self> {
        let managed_provider = if let Some(models) = &config.managed_models {
            anyhow::ensure!(
                config.auth_mode == AuthMode::Required,
                "managed provider requires relay authentication"
            );
            let approved_models: Vec<String> = models
                .split(',')
                .map(str::trim)
                .map(str::to_owned)
                .collect();
            anyhow::ensure!(
                approved_models
                    .iter()
                    .all(|model| !model.is_empty() && model != "auto"),
                "managed model IDs must be nonempty and cannot be auto"
            );
            let key = std::env::var("GARDEN_RELAY_UPSTREAM_API_KEY")?;
            anyhow::ensure!(!key.trim().is_empty(), "managed provider key is empty");
            let mut bearer = axum::http::HeaderValue::from_str(&format!("Bearer {key}"))?;
            bearer.set_sensitive(true);
            Some(ManagedProvider {
                bearer,
                approved_models,
            })
        } else {
            None
        };
        let routing = RoutingConfig::load(
            config.routing_file.as_deref(),
            config.auth_mode,
            managed_provider
                .as_ref()
                .map(|p| p.approved_models.as_slice()),
        )?;
        let storage = Storage::open(&config.database_path)?;
        let policies = PolicyEngine::from_dir(&config.policy_dir)?.list_policies();
        for policy in policies
            .iter()
            .chain(storage.list_scoped_policies()?.iter().map(|s| &s.policy))
        {
            routing.validate_policy(policy)?;
        }
        for policy in policies {
            storage.save_policy(&policy)?;
        }
        let policy_engine = PolicyEngine::from_scoped_policies(storage.list_scoped_policies()?);
        let mut state = Self::with_storage(
            OpenAiCompatibleClient::with_timeouts(
                config.openai_base_url.clone(),
                config.connect_timeout,
                config.completion_timeout,
            )?,
            LifecycleStore::new(config.lifecycle_store_capacity),
            policy_engine,
            storage,
        )
        .with_auth_mode(config.auth_mode);
        state.auth = state.auth.clone().with_operator_config(
            config.bootstrap_token.clone(),
            config.operator_session_ttl_seconds,
        );
        state.session_cookie_secure = config.session_cookie_secure;
        state.capture_content = config.capture_content;
        state.retention_seconds = config.retention_seconds;
        state.routing = routing;
        state.stream_idle_timeout = config.stream_idle_timeout;
        state.managed_provider = managed_provider;
        state.expire_lifecycles()?;
        Ok(state)
    }

    #[cfg(test)]
    pub fn new(
        openai: OpenAiCompatibleClient,
        lifecycle_store: LifecycleStore,
        policy_engine: PolicyEngine,
    ) -> Self {
        Self::with_storage(
            openai,
            lifecycle_store,
            policy_engine,
            Storage::in_memory().expect("in-memory storage"),
        )
    }

    pub fn with_storage(
        openai: OpenAiCompatibleClient,
        lifecycle_store: LifecycleStore,
        policy_engine: PolicyEngine,
        storage: Storage,
    ) -> Self {
        let auth = AuthService::new(storage.clone());
        Self {
            openai,
            lifecycle_store,
            policy_engine,
            storage,
            auth,
            auth_mode: AuthMode::Disabled,
            session_cookie_secure: false,
            managed_provider: None,
            routing: RoutingConfig::default(),
            stream_idle_timeout: std::time::Duration::from_secs(30),
            capture_content: false,
            retention_seconds: None,
        }
    }

    pub fn with_auth_mode(mut self, auth_mode: AuthMode) -> Self {
        self.auth_mode = auth_mode;
        self
    }

    pub fn expire_lifecycles(&self) -> anyhow::Result<()> {
        if let Some(seconds) = self.retention_seconds {
            let cutoff = unix_seconds().saturating_sub(seconds);
            self.lifecycle_store.purge(cutoff);
            self.storage.purge_lifecycles(cutoff)?;
        }
        Ok(())
    }

    pub fn save_lifecycle(&self, mut snapshot: LifecycleSnapshot) {
        if !self.capture_content
            && let Some(request) = &mut snapshot.relay_request
        {
            request.messages.clear();
            request.metadata.provider_metadata = None;
        }
        if let Err(error) = self.expire_lifecycles() {
            tracing::error!(%error, "failed to expire lifecycle records");
        }
        self.lifecycle_store.save(snapshot.clone());
        if let Err(error) = self.storage.save_lifecycle(&snapshot) {
            tracing::error!("failed to persist lifecycle snapshot: {error}");
        }
    }
}

#[derive(Debug, Clone)]
pub struct LifecycleStore {
    inner: Arc<Mutex<LifecycleStoreInner>>,
    capacity: usize,
}

impl LifecycleStore {
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(LifecycleStoreInner::default())),
            capacity: capacity.max(1),
        }
    }

    pub fn save(&self, snapshot: LifecycleSnapshot) {
        let Some(mut inner) = self.lock_inner() else {
            return;
        };

        if !inner.snapshots.contains_key(&snapshot.request_id) {
            inner.request_ids.push_back(snapshot.request_id.clone());
        }

        inner
            .snapshots
            .insert(snapshot.request_id.clone(), (unix_seconds(), snapshot));

        while inner.snapshots.len() > self.capacity {
            let Some(request_id) = inner.request_ids.pop_front() else {
                break;
            };
            inner.snapshots.remove(&request_id);
        }
    }

    pub fn get(&self, request_id: &str) -> Option<LifecycleSnapshot> {
        self.lock_inner()?
            .snapshots
            .get(request_id)
            .map(|(_, snapshot)| snapshot.clone())
    }

    pub fn list(&self) -> Vec<LifecycleSnapshot> {
        let Some(inner) = self.lock_inner() else {
            return Vec::new();
        };

        inner
            .request_ids
            .iter()
            .filter_map(|request_id| {
                inner
                    .snapshots
                    .get(request_id)
                    .map(|(_, snapshot)| snapshot.clone())
            })
            .collect()
    }

    fn purge(&self, cutoff: i64) {
        if let Some(mut inner) = self.lock_inner() {
            let LifecycleStoreInner {
                snapshots,
                request_ids,
            } = &mut *inner;
            snapshots.retain(|_, (timestamp, _)| *timestamp > cutoff);
            request_ids.retain(|id| snapshots.contains_key(id));
        }
    }

    fn lock_inner(&self) -> Option<MutexGuard<'_, LifecycleStoreInner>> {
        match self.inner.lock() {
            Ok(inner) => Some(inner),
            Err(error) => {
                tracing::error!("lifecycle store lock poisoned: {error}");
                None
            }
        }
    }
}

impl Default for LifecycleStore {
    fn default() -> Self {
        Self::new(1_000)
    }
}

#[derive(Debug, Default)]
struct LifecycleStoreInner {
    snapshots: HashMap<String, (i64, LifecycleSnapshot)>,
    request_ids: VecDeque<String>,
}

fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use crate::lifecycle::{LifecyclePhase, RequestLifecycle};

    use super::*;

    #[test]
    fn strips_prompt_and_provider_metadata_before_both_writes() {
        let state = AppState::new(
            OpenAiCompatibleClient::new("http://localhost".into()),
            LifecycleStore::default(),
            PolicyEngine::default(),
        );
        let mut snapshot = snapshot_with_id("redacted");
        snapshot.relay_request = Some(serde_json::from_value(serde_json::json!({
            "operation":"chat_completion", "model":"example", "messages":[{"role":"user","content":"private prompt"}],
            "metadata":{"tenant_id":"tenant", "provider_metadata":{"secret":"private metadata"}}, "options":{}
        })).unwrap());
        state.save_lifecycle(snapshot);
        for record in [
            state.lifecycle_store.get("redacted").unwrap(),
            state.storage.get_lifecycle("redacted").unwrap().unwrap(),
        ] {
            let request = record.relay_request.unwrap();
            assert!(request.messages.is_empty());
            assert!(request.metadata.provider_metadata.is_none());
            assert_eq!(request.metadata.tenant_id.as_deref(), Some("tenant"));
        }
    }

    #[test]
    fn purges_expired_records_from_cache_and_storage() {
        let state = AppState::new(
            OpenAiCompatibleClient::new("http://localhost".into()),
            LifecycleStore::default(),
            PolicyEngine::default(),
        );
        state.save_lifecycle(snapshot_with_id("expired"));
        let cutoff = unix_seconds() + 1;
        state.lifecycle_store.purge(cutoff);
        state.storage.purge_lifecycles(cutoff).unwrap();
        assert!(state.lifecycle_store.get("expired").is_none());
        assert!(state.lifecycle_store.list().is_empty());
        assert!(state.storage.get_lifecycle("expired").unwrap().is_none());
    }

    #[test]
    fn keeps_snapshots_in_insertion_order() {
        let store = LifecycleStore::new(10);
        let first = snapshot_with_id("first");
        let second = snapshot_with_id("second");

        store.save(first);
        store.save(second);

        let request_ids = store
            .list()
            .into_iter()
            .map(|snapshot| snapshot.request_id)
            .collect::<Vec<_>>();

        assert_eq!(request_ids, vec!["first", "second"]);
    }

    #[test]
    fn evicts_oldest_snapshot_when_capacity_is_reached() {
        let store = LifecycleStore::new(1);

        store.save(snapshot_with_id("first"));
        store.save(snapshot_with_id("second"));

        assert!(store.get("first").is_none());
        assert!(store.get("second").is_some());
    }

    fn snapshot_with_id(request_id: &str) -> LifecycleSnapshot {
        let mut lifecycle = RequestLifecycle::new();
        lifecycle.record_phase(LifecyclePhase::RequestReceived);
        lifecycle.record_success(StatusCode::OK);

        LifecycleSnapshot {
            request_id: request_id.to_owned(),
            ..lifecycle.snapshot()
        }
    }
}
