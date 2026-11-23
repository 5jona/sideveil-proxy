//! Central controller orchestrating subscription state, Mihomo supervision,
//! TUN routing with fail-safe rollback, scheduled refresh, and JSON-RPC 2.0 dispatch.

mod error;
mod lifecycle;
mod nodes;
mod subscriptions;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use proxy_core::PLUGIN_ID;
use proxy_core::rpc::{
    NodesListResponse, SetAutoUpdateParams, SetEnabledParams, SetModeParams, SetRoutingModeParams,
    events, methods,
};
use proxy_core::state::{PersistedState, load_state, save_state};
use proxy_core::types::{ProxyGroupView, ProxyStatusResponse};
use serde_json::{Value, json};
use tokio::sync::{Mutex, broadcast, watch};

use self::error::{ControllerError, ControllerResult};
use crate::hub_client::{HostEventEnvelope, RpcRequest, RpcResponse};
use crate::mihomo_api::MihomoApiClient;
use crate::mihomo_proc::ManagedMihomo;

#[derive(Debug)]
pub(super) struct RuntimeSlot {
    pub(super) state: PersistedState,
    pub(super) proc: Option<ManagedMihomo>,
    pub(super) proc_generation: Option<u64>,
    pub(super) next_generation: u64,
    pub(super) api: Option<MihomoApiClient>,
    pub(super) controller_secret: Option<String>,
    pub(super) core_version: Option<String>,
    pub(super) last_error: Option<String>,
    pub(super) fallback_active: bool,
}

#[derive(Debug)]
pub struct ProxyController {
    pub(super) data_dir: PathBuf,
    pub(super) mihomo_bin: PathBuf,
    /// Serializes core start/stop/reload, routing transitions, and crash recovery.
    pub(super) lifecycle_lock: Mutex<()>,
    pub(super) inner: Mutex<RuntimeSlot>,
    events_tx: broadcast::Sender<HostEventEnvelope>,
    pub(super) seq: AtomicU32,
}

impl ProxyController {
    pub fn new(data_dir: PathBuf, mihomo_bin: PathBuf) -> Self {
        let state = match load_state(&data_dir) {
            Ok(state) => state,
            Err(err) => {
                eprintln!("[{PLUGIN_ID}] failed to load persisted state, using defaults: {err}");
                PersistedState::default()
            }
        };
        let (events_tx, _) = broadcast::channel(64);
        Self {
            data_dir,
            mihomo_bin,
            lifecycle_lock: Mutex::new(()),
            inner: Mutex::new(RuntimeSlot {
                state,
                proc: None,
                proc_generation: None,
                next_generation: 0,
                api: None,
                controller_secret: None,
                core_version: None,
                last_error: None,
                fallback_active: false,
            }),
            events_tx,
            seq: AtomicU32::new(1),
        }
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<HostEventEnvelope> {
        self.events_tx.subscribe()
    }

    pub async fn startup_restore(self: &Arc<Self>) {
        let life = self.lifecycle_lock.lock().await;
        let should_start = {
            let guard = self.inner.lock().await;
            guard.state.enabled && guard.state.active_subscription_id.is_some()
        };
        if should_start && let Err(err) = self.start_core_locked(&life).await {
            let mut guard = self.inner.lock().await;
            guard.last_error = Some(err.to_string());
        }
    }

    pub async fn shutdown(&self) {
        let life = self.lifecycle_lock.lock().await;
        self.stop_core_locked(&life).await;
    }

    pub async fn run_auto_refresh_loop(self: Arc<Self>, mut shutdown_rx: watch::Receiver<bool>) {
        let mut interval = tokio::time::interval(Duration::from_secs(1800));
        interval.tick().await;
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    self.refresh_due_subscriptions().await;
                }
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
            }
        }
    }

    pub async fn handle_rpc(self: &Arc<Self>, req: RpcRequest) -> RpcResponse {
        let id = req.id;
        let params = req.params.unwrap_or(Value::Null);
        let outcome: ControllerResult<Value> = match req.method.as_str() {
            methods::PROXY_GET_STATUS => Ok(self.status_json().await),
            methods::PROXY_SET_ENABLED => self.rpc_set_enabled(params).await,
            methods::PROXY_SET_MODE => self.rpc_set_mode(params).await,
            methods::PROXY_SET_ROUTING_MODE => self.rpc_set_routing_mode(params).await,
            methods::PROXY_SET_AUTO_UPDATE => self.rpc_set_auto_update(params).await,
            methods::PROXY_ROLLBACK_NETWORK => Ok(self.rpc_rollback_network().await),
            methods::SUBSCRIPTION_LIST => Ok(self.rpc_list_subscriptions().await),
            methods::SUBSCRIPTION_IMPORT => self.rpc_import_subscription(params).await,
            methods::SUBSCRIPTION_REFRESH => self.rpc_refresh_subscription(params).await,
            methods::SUBSCRIPTION_SELECT => self.rpc_select_subscription(params).await,
            methods::SUBSCRIPTION_DELETE => self.rpc_delete_subscription(params).await,
            methods::NODES_LIST => self.rpc_list_nodes().await,
            methods::NODES_SELECT => self.rpc_select_node(params).await,
            methods::NODES_TEST_DELAY => self.rpc_test_delay(params).await,
            methods::NODES_TEST_GROUP_DELAY => self.rpc_test_group_delay(params).await,
            other => Err(ControllerError::MethodNotFound(other.to_owned())),
        };
        match outcome {
            Ok(val) => RpcResponse::ok(id, val),
            Err(err) => RpcResponse::err(id, err.rpc_code(), err.to_string()),
        }
    }

    async fn rpc_rollback_network(&self) -> Value {
        let life = self.lifecycle_lock.lock().await;
        self.stop_core_locked(&life).await;
        let status = {
            let mut guard = self.inner.lock().await;
            guard.state.enabled = false;
            guard.fallback_active = false;
            guard.last_error = None;
            self.persist_state_logged(&guard.state, "rollbackNetwork");
            self.build_status(&guard)
        };
        drop(life);
        self.emit_status(&status);
        self.emit_current_groups().await;
        to_value(&status)
    }

    async fn rpc_set_enabled(self: &Arc<Self>, params: Value) -> ControllerResult<Value> {
        let p: SetEnabledParams = parse_params(params)?;
        let life = self.lifecycle_lock.lock().await;
        if p.enabled {
            {
                let mut guard = self.inner.lock().await;
                guard.state.enabled = true;
                save_state(&self.data_dir, &guard.state)?;
            }
            if let Err(err) = self.start_core_locked(&life).await {
                let status = {
                    let mut guard = self.inner.lock().await;
                    guard.state.enabled = false;
                    guard.last_error = Some(err.to_string());
                    self.persist_state_logged(&guard.state, "setEnabled failure rollback");
                    self.build_status(&guard)
                };
                drop(life);
                self.emit_status(&status);
                return Err(err);
            }
            let status = self.get_status().await;
            drop(life);
            self.emit_status(&status);
            Ok(to_value(&status))
        } else {
            self.stop_core_locked(&life).await;
            let status = {
                let mut guard = self.inner.lock().await;
                guard.state.enabled = false;
                guard.fallback_active = false;
                guard.last_error = None;
                self.persist_state_logged(&guard.state, "setEnabled(false)");
                self.build_status(&guard)
            };
            drop(life);
            self.emit_status(&status);
            self.emit_current_groups().await;
            Ok(to_value(&status))
        }
    }

    async fn rpc_set_mode(self: &Arc<Self>, params: Value) -> ControllerResult<Value> {
        let p: SetModeParams = parse_params(params)?;
        let api = {
            let mut guard = self.inner.lock().await;
            guard.state.proxy_mode = p.mode;
            save_state(&self.data_dir, &guard.state)?;
            guard.api.clone()
        };
        if let Some(client) = api {
            client.set_mode(p.mode).await?;
        }
        let status = self.get_status().await;
        self.emit_status(&status);
        Ok(to_value(&status))
    }

    async fn rpc_set_routing_mode(self: &Arc<Self>, params: Value) -> ControllerResult<Value> {
        let p: SetRoutingModeParams = parse_params(params)?;
        let life = self.lifecycle_lock.lock().await;
        let was_running = {
            let mut guard = self.inner.lock().await;
            guard.state.routing_mode = p.routing_mode;
            guard.fallback_active = false;
            save_state(&self.data_dir, &guard.state)?;
            guard.proc.is_some()
        };
        if was_running {
            self.stop_core_locked(&life).await;
            self.start_core_locked(&life).await?;
        }
        let status = self.get_status().await;
        drop(life);
        self.emit_status(&status);
        Ok(to_value(&status))
    }

    async fn rpc_set_auto_update(&self, params: Value) -> ControllerResult<Value> {
        let p: SetAutoUpdateParams = parse_params(params)?;
        let mut guard = self.inner.lock().await;
        guard.state.auto_update_hours = p.hours;
        save_state(&self.data_dir, &guard.state)?;
        let status = self.build_status(&guard);
        drop(guard);
        self.emit_status(&status);
        Ok(to_value(&status))
    }

    pub(super) fn persist_state_logged(&self, state: &PersistedState, context: &str) {
        if let Err(err) = save_state(&self.data_dir, state) {
            eprintln!("[{PLUGIN_ID}] failed to persist state ({context}): {err}");
        }
    }

    pub(super) async fn get_status(&self) -> ProxyStatusResponse {
        let guard = self.inner.lock().await;
        self.build_status(&guard)
    }

    async fn status_json(&self) -> Value {
        let status = self.get_status().await;
        to_value(&status)
    }

    pub(super) fn build_status(&self, guard: &RuntimeSlot) -> ProxyStatusResponse {
        ProxyStatusResponse {
            running: guard.proc.is_some(),
            core_available: self.mihomo_bin.is_file(),
            core_version: guard.core_version.clone(),
            proxy_mode: guard.state.proxy_mode,
            routing_mode: guard.state.routing_mode,
            active_subscription_id: guard.state.active_subscription_id.clone(),
            last_error: guard.last_error.clone(),
            fallback_active: guard.fallback_active,
            mixed_port: guard.state.mixed_port,
            auto_update_hours: guard.state.auto_update_hours,
        }
    }

    pub(super) fn emit_status(&self, status: &ProxyStatusResponse) {
        let _ = self.events_tx.send(HostEventEnvelope {
            event: events::STATUS_CHANGED.to_owned(),
            payload: Some(to_value(status)),
        });
    }

    pub(super) fn emit_groups(&self, groups: Vec<ProxyGroupView>, live: bool) {
        let _ = self.events_tx.send(HostEventEnvelope {
            event: events::GROUPS_UPDATED.to_owned(),
            payload: Some(to_value(&NodesListResponse {
                groups,
                live,
                updated_at_ms: now_ms(),
            })),
        });
    }
}

fn parse_params<T: serde::de::DeserializeOwned>(params: Value) -> ControllerResult<T> {
    serde_json::from_value(params)
        .map_err(|e| ControllerError::InvalidParams(format!("invalid params: {e}")))
}

pub(super) fn to_value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or_else(|_| json!({}))
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
