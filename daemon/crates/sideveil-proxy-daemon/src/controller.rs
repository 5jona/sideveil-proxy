//! Central controller orchestrating subscription state, Mihomo supervision,
//! TUN routing with fail-safe rollback, scheduled refresh, and JSON-RPC 2.0 dispatch.

mod error;
mod lifecycle;
mod nodes;
mod subscriptions;
#[cfg(test)]
mod tests;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use proxy_core::PLUGIN_ID;
use proxy_core::rpc::{NodesListResponse, SubscriptionListResponse, events, methods};
use proxy_core::state::{
    PersistedState, StoredSubscription, load_state, remove_subscription_yaml, save_state,
    save_subscription_yaml,
};
use proxy_core::types::{ProxyGroupView, ProxyStatusResponse};
use serde_json::{Value, json};
use sideveil_plugin_sdk::{CancellationToken, PluginRpcError};
use sideveil_protocol::rpc::HostEventEnvelope;
use tokio::sync::{Mutex, broadcast};

use self::error::{ControllerError, ControllerResult};
use crate::mihomo_api::MihomoApiClient;
use crate::mihomo_proc::ManagedMihomo;

/// Mutable in-memory runtime slot guarded by [`ProxyController::inner`].
#[derive(Debug)]
struct RuntimeSlot {
    state: PersistedState,
    proc: Option<ManagedMihomo>,
    proc_generation: Option<u64>,
    next_generation: u64,
    api: Option<MihomoApiClient>,
    controller_secret: Option<String>,
    core_version: Option<String>,
    last_error: Option<String>,
    fallback_active: bool,
}

impl RuntimeSlot {
    const fn new(state: PersistedState) -> Self {
        Self {
            state,
            proc: None,
            proc_generation: None,
            next_generation: 0,
            api: None,
            controller_secret: None,
            core_version: None,
            last_error: None,
            fallback_active: false,
        }
    }

    fn snapshot_status(&self, core_available: bool) -> ProxyStatusResponse {
        ProxyStatusResponse {
            running: self.proc.is_some(),
            core_available,
            core_version: self.core_version.clone(),
            proxy_mode: self.state.proxy_mode,
            routing_mode: self.state.routing_mode,
            active_subscription_id: self.state.active_subscription_id.clone(),
            last_error: self.last_error.clone(),
            fallback_active: self.fallback_active,
            mixed_port: self.state.mixed_port,
            auto_update_hours: self.state.auto_update_hours,
        }
    }

    fn subscription_list_response(&self) -> SubscriptionListResponse {
        SubscriptionListResponse {
            subscriptions: self
                .state
                .subscriptions
                .iter()
                .map(StoredSubscription::to_summary)
                .collect(),
            active_id: self.state.active_subscription_id.clone(),
        }
    }

    fn remote_sub_url(&self, id: &str) -> ControllerResult<String> {
        let sub = self
            .state
            .subscriptions
            .iter()
            .find(|s| s.id == id)
            .ok_or(ControllerError::SubscriptionNotFound)?;
        sub.url
            .clone()
            .ok_or(ControllerError::NoRemoteSubscriptionUrl)
    }
}

/// Primary SideVeil Proxy state machine and JSON-RPC 2.0 request handler.
#[derive(Debug)]
pub struct ProxyController {
    data_dir: PathBuf,
    mihomo_bin: PathBuf,
    lifecycle_lock: Mutex<()>,
    inner: Mutex<RuntimeSlot>,
    events_tx: broadcast::Sender<HostEventEnvelope>,
    seq: AtomicU32,
}

impl ProxyController {
    /// Initializes the controller by loading persisted state from `data_dir` (or falling back to defaults).
    pub fn new(data_dir: PathBuf, mihomo_bin: PathBuf) -> Self {
        let state = load_state(&data_dir).unwrap_or_else(|err| {
            eprintln!("[{PLUGIN_ID}] failed to load persisted state, using defaults: {err}");
            PersistedState::default()
        });
        let (events_tx, _) = broadcast::channel(64);
        Self {
            data_dir,
            mihomo_bin,
            lifecycle_lock: Mutex::new(()),
            inner: Mutex::new(RuntimeSlot::new(state)),
            events_tx,
            seq: AtomicU32::new(1),
        }
    }

    /// Subscribes to outbound [`HostEventEnvelope`] notifications (`proxy.statusChanged`, `proxy.groupsUpdated`).
    pub fn subscribe_events(&self) -> broadcast::Receiver<HostEventEnvelope> {
        self.events_tx.subscribe()
    }

    /// Restores the proxy core at daemon boot if `enabled` and an active subscription are persisted.
    pub async fn startup_restore(self: &Arc<Self>) {
        let life = self.lifecycle_lock.lock().await;
        let should_start = {
            let g = self.inner.lock().await;
            g.state.enabled && g.state.active_subscription_id.is_some()
        };
        if should_start && let Err(err) = self.start_core_locked(&life).await {
            self.inner.lock().await.last_error = Some(err.to_string());
        }
    }

    /// Rolls back TUN routing and terminates any supervised Mihomo child process before daemon exit.
    pub async fn shutdown(&self) {
        let life = self.lifecycle_lock.lock().await;
        self.stop_core_locked(&life).await;
    }

    /// Periodically checks and refreshes remote subscriptions whose `auto_update_hours` deadline elapsed.
    pub(crate) async fn run_auto_refresh_loop(self: Arc<Self>, cancel: CancellationToken) {
        let mut interval = tokio::time::interval(Duration::from_secs(1800));
        interval.tick().await;
        loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => break,
                _ = interval.tick() => self.refresh_due_subscriptions().await,
            }
        }
    }

    /// Dispatches a single inbound JSON-RPC 2.0 request to its typed controller handler.
    pub(crate) async fn dispatch_rpc(
        self: &Arc<Self>,
        method: &str,
        params: Option<Value>,
    ) -> Result<Value, PluginRpcError> {
        let p = params.unwrap_or(Value::Null);
        let outcome: ControllerResult<Value> = match method {
            methods::PROXY_GET_STATUS => Ok(to_value(&self.get_status().await)),
            methods::PROXY_SET_ENABLED => self.rpc_set_enabled(p).await,
            methods::PROXY_SET_MODE => self.rpc_set_mode(p).await,
            methods::PROXY_SET_ROUTING_MODE => self.rpc_set_routing_mode(p).await,
            methods::PROXY_SET_AUTO_UPDATE => self.rpc_set_auto_update(p).await,
            methods::PROXY_ROLLBACK_NETWORK => Ok(self.rpc_rollback_network().await),
            methods::SUBSCRIPTION_LIST => Ok(self.rpc_list_subscriptions().await),
            methods::SUBSCRIPTION_IMPORT => self.rpc_import_subscription(p).await,
            methods::SUBSCRIPTION_REFRESH => self.rpc_refresh_subscription(p).await,
            methods::SUBSCRIPTION_SELECT => self.rpc_select_subscription(p).await,
            methods::SUBSCRIPTION_DELETE => self.rpc_delete_subscription(p).await,
            methods::NODES_LIST => self.rpc_list_nodes().await,
            methods::NODES_SELECT => self.rpc_select_node(p).await,
            methods::NODES_TEST_DELAY => self.rpc_test_delay(p).await,
            methods::NODES_TEST_GROUP_DELAY => self.rpc_test_group_delay(p).await,
            other => Err(ControllerError::MethodNotFound(other.to_owned())),
        };
        outcome.map_err(|err| PluginRpcError::new(err.rpc_code(), err.to_string()))
    }

    #[cfg(test)]
    pub(crate) async fn handle_rpc(
        self: &Arc<Self>,
        req: sideveil_protocol::rpc::RpcRequest,
    ) -> sideveil_protocol::rpc::RpcResponse {
        match self.dispatch_rpc(&req.method, req.params).await {
            Ok(val) => sideveil_protocol::rpc::RpcResponse::ok(req.id, val),
            Err(err) => err.into_rpc_response(req.id),
        }
    }

    async fn is_core_available(&self) -> bool {
        let bin = self.mihomo_bin.clone();
        tokio::task::spawn_blocking(move || bin.is_file())
            .await
            .unwrap_or(false)
    }

    async fn mutate_state(&self, f: impl FnOnce(&mut RuntimeSlot)) -> PersistedState {
        let mut g = self.inner.lock().await;
        f(&mut g);
        g.state.clone()
    }

    async fn persist_state(&self, state: PersistedState) -> ControllerResult<()> {
        let data_dir = self.data_dir.clone();
        tokio::task::spawn_blocking(move || save_state(&data_dir, &state))
            .await
            .map_err(|err| ControllerError::Io(io::Error::other(err.to_string())))??;
        Ok(())
    }

    async fn persist_state_logged(&self, state: PersistedState, context: &'static str) {
        if let Err(err) = self.persist_state(state).await {
            eprintln!("[{PLUGIN_ID}] failed to persist state ({context}): {err}");
        }
    }

    async fn save_sub_yaml_async(&self, id: String, yaml: String) -> ControllerResult<()> {
        let data_dir = self.data_dir.clone();
        tokio::task::spawn_blocking(move || save_subscription_yaml(&data_dir, &id, &yaml))
            .await
            .map_err(|err| ControllerError::Io(io::Error::other(err.to_string())))??;
        Ok(())
    }

    async fn remove_sub_yaml_logged(&self, id: String) {
        let data_dir = self.data_dir.clone();
        if let Ok(Err(err)) =
            tokio::task::spawn_blocking(move || remove_subscription_yaml(&data_dir, &id)).await
        {
            eprintln!("[{PLUGIN_ID}] failed to remove subscription YAML: {err}");
        }
    }

    async fn get_status(&self) -> ProxyStatusResponse {
        let core_available = self.is_core_available().await;
        self.inner.lock().await.snapshot_status(core_available)
    }

    fn emit_status(&self, status: &ProxyStatusResponse) {
        let _ = self.events_tx.send(HostEventEnvelope {
            event: events::STATUS_CHANGED.to_owned(),
            payload: Some(to_value(status)),
        });
    }

    fn emit_groups(&self, groups: Vec<ProxyGroupView>, live: bool) {
        let payload = NodesListResponse {
            groups,
            live,
            updated_at_ms: now_ms(),
        };
        let _ = self.events_tx.send(HostEventEnvelope {
            event: events::GROUPS_UPDATED.to_owned(),
            payload: Some(to_value(&payload)),
        });
    }
}

fn parse_params<T: serde::de::DeserializeOwned>(params: Value) -> ControllerResult<T> {
    serde_json::from_value(params)
        .map_err(|e| ControllerError::InvalidParams(format!("invalid params: {e}")))
}

fn to_value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or_else(|_| json!({}))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
