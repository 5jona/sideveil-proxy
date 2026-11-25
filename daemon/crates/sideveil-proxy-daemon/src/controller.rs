//! Central controller orchestrating subscription state, Mihomo supervision,
//! TUN routing with fail-safe rollback, scheduled refresh, and JSON-RPC 2.0 dispatch.

mod error;
mod lifecycle;
mod nodes;
mod settings;
#[cfg(test)]
mod settings_tests;
mod slot;
mod smart;
mod subscriptions;
mod telemetry;
#[cfg(test)]
mod tests;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use proxy_core::PLUGIN_ID;
use proxy_core::rpc::{NodesListResponse, events, methods};
use proxy_core::state::{
    PersistedState, load_state, remove_subscription_yaml, save_state, save_subscription_yaml,
};
use proxy_core::types::{ProxyGroupView, ProxyStatusResponse, SmartNetworkEnv};
use serde_json::{Value, json};
use sideveil_plugin_sdk::{CancellationToken, PluginRpcError};
use sideveil_protocol::rpc::HostEventEnvelope;
use tokio::sync::{Mutex, broadcast};

use self::error::{ControllerError, ControllerResult};
use self::slot::RuntimeSlot;
use crate::smart_toggle::detect_network_environment;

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
    /// When smart-toggle is enabled, probes the gateway first to avoid grabbing traffic on an
    /// OpenClash side-router LAN.
    pub async fn startup_restore(self: &Arc<Self>) {
        let life = self.lifecycle_lock.lock().await;
        let (should_start, smart_cfg) = {
            let g = self.inner.lock().await;
            (
                g.state.enabled && g.state.active_subscription_id.is_some(),
                g.state.smart_toggle.clone(),
            )
        };
        if !should_start {
            return;
        }
        if smart_cfg.enabled && smart_cfg.auto_disable_on_lan {
            let detected = detect_network_environment(&smart_cfg, None, None).await;
            if matches!(
                detected.environment,
                SmartNetworkEnv::Openclash | SmartNetworkEnv::TrustedWifi
            ) {
                let core_available = self.is_core_available().await;
                let status = {
                    let mut g = self.inner.lock().await;
                    g.smart_state.environment = detected.environment;
                    g.smart_state.current_ssid = detected.current_ssid;
                    g.smart_state.reason = Some(detected.reason);
                    g.smart_state.auto_paused = true;
                    g.fallback_active = false;
                    g.snapshot_status(core_available)
                };
                drop(life);
                self.emit_status(&status);
                return;
            }
        }
        if let Err(err) = self.start_core_locked(&life).await {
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
            methods::PROXY_GET_SETTINGS => Ok(self.rpc_get_settings().await),
            methods::PROXY_UPDATE_ADVANCED_CONFIG => self.rpc_update_advanced_config(p).await,
            methods::PROXY_UPDATE_SMART_TOGGLE => self.rpc_update_smart_toggle(p).await,
            methods::PROXY_EVALUATE_SMART_TOGGLE => Ok(self.rpc_evaluate_smart_toggle().await),
            methods::PROXY_SET_APP_ROUTING => self.rpc_set_app_routing(p).await,
            methods::PROXY_TOGGLE_APP_PACKAGE => self.rpc_toggle_app_package(p).await,
            methods::PROXY_CLOSE_CONNECTIONS => self.rpc_close_connections().await,
            methods::PROXY_GET_TRAFFIC => self.rpc_get_traffic().await,
            methods::PROXY_LIST_CONNECTIONS => self.rpc_list_connections(p).await,
            methods::PROXY_RUN_DIAGNOSTICS => Ok(self.rpc_run_diagnostics().await),
            methods::PROXY_UPDATE_SUBSCRIPTION => self.rpc_update_subscription(p).await,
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
