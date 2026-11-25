//! Node listing, selection, mode switching, and delay testing RPC handlers for `ProxyController`.

use std::sync::Arc;

use proxy_core::groups::{extract_group_order, parse_static_groups_for_mode};
use proxy_core::rpc::{
    NodesListResponse, SelectNodeParams, SelectNodeResponse, SetAutoUpdateParams, SetEnabledParams,
    SetModeParams, SetRoutingModeParams, TestDelayParams, TestDelayResponse, TestGroupDelayParams,
    TestGroupDelayResponse,
};
use proxy_core::state::load_subscription_yaml;
use proxy_core::subscription::validate_subscription_url;
use proxy_core::types::{ProxyGroupView, ProxyMode};
use proxy_core::{DEFAULT_DELAY_TEST_URL, DEFAULT_DELAY_TIMEOUT_MS};
use serde_json::Value;
use tokio::sync::MutexGuard;

use super::error::{ControllerError, ControllerResult};
use super::lifecycle::sync_global_selector_if_direct;
use super::{ProxyController, now_ms, parse_params, to_value};

pub(super) const MIN_DELAY_TIMEOUT_MS: u32 = 500;
pub(super) const MAX_DELAY_TIMEOUT_MS: u32 = 15_000;

/// Validates an optional delay probe URL and clamps `timeout_ms` into `[500, 15000]`.
pub(super) fn resolve_delay_probe_args(
    raw_url: Option<&str>,
    raw_timeout_ms: Option<u32>,
) -> ControllerResult<(&str, u32)> {
    let url = match raw_url.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => {
            validate_subscription_url(custom).map_err(|e| {
                ControllerError::InvalidParams(format!("invalid delay probe URL: {e}"))
            })?;
            custom
        }
        None => DEFAULT_DELAY_TEST_URL,
    };
    let timeout_ms = raw_timeout_ms
        .unwrap_or(DEFAULT_DELAY_TIMEOUT_MS)
        .clamp(MIN_DELAY_TIMEOUT_MS, MAX_DELAY_TIMEOUT_MS);
    Ok((url, timeout_ms))
}

impl ProxyController {
    async fn stop_and_disable_locked(&self, life: MutexGuard<'_, ()>, ctx: &'static str) -> Value {
        self.stop_core_locked(&life).await;
        let s = self
            .mutate_state(|g| {
                g.state.enabled = false;
                g.fallback_active = false;
                g.last_error = None;
                g.manual_override = true;
                g.smart_state.auto_paused = false;
            })
            .await;
        self.persist_state_logged(s, ctx).await;
        let status = self.get_status().await;
        drop(life);
        self.emit_status(&status);
        self.emit_current_groups().await;
        to_value(&status)
    }

    /// Handles `proxy.rollbackNetwork` by tearing down TUN routing and stopping the core.
    pub(super) async fn rpc_rollback_network(&self) -> Value {
        let life = self.lifecycle_lock.lock().await;
        self.stop_and_disable_locked(life, "rollbackNetwork").await
    }

    /// Handles `proxy.setEnabled` by starting or stopping the Mihomo core with fail-safe rollback.
    pub(super) async fn rpc_set_enabled(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let p: SetEnabledParams = parse_params(params)?;
        let life = self.lifecycle_lock.lock().await;
        if !p.enabled {
            return Ok(self
                .stop_and_disable_locked(life, "setEnabled(false)")
                .await);
        }
        let s = self
            .mutate_state(|g| {
                g.state.enabled = true;
                g.manual_override = true;
                g.smart_state.auto_paused = false;
            })
            .await;
        self.persist_state(s).await?;
        if let Err(err) = self.start_core_locked(&life).await {
            let msg = err.to_string();
            let rb = self
                .mutate_state(|g| {
                    g.state.enabled = false;
                    g.last_error = Some(msg);
                })
                .await;
            self.persist_state_logged(rb, "setEnabled failure rollback")
                .await;
            let status = self.get_status().await;
            drop(life);
            self.emit_status(&status);
            return Err(err);
        }
        let status = self.get_status().await;
        drop(life);
        self.emit_status(&status);
        Ok(to_value(&status))
    }

    /// Handles `proxy.setMode` by updating the persisted ClashMeta traffic matching mode,
    /// patching the live Mihomo controller, syncing `GLOBAL` away from `DIRECT`, and flushing
    /// stale connections.
    pub(super) async fn rpc_set_mode(&self, params: Value) -> ControllerResult<Value> {
        let p: SetModeParams = parse_params(params)?;
        let (s, api, active_sub_id) = {
            let mut g = self.inner.lock().await;
            g.state.proxy_mode = p.mode;
            (
                g.state.clone(),
                g.api.clone(),
                g.state.active_subscription_id.clone(),
            )
        };
        self.persist_state(s).await?;
        if let Some(client) = api {
            client.set_mode(p.mode).await?;
            if p.mode == ProxyMode::Global {
                let group_order = self.load_group_order(active_sub_id).await;
                sync_global_selector_if_direct(&client, &group_order).await;
            }
            let _ = client.close_all_connections().await;
        }
        let status = self.get_status().await;
        self.emit_status(&status);
        self.emit_current_groups().await;
        Ok(to_value(&status))
    }

    /// Handles `proxy.setRoutingMode` by updating `tun`/`local` mode and restarting Mihomo if active.
    pub(super) async fn rpc_set_routing_mode(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let p: SetRoutingModeParams = parse_params(params)?;
        let life = self.lifecycle_lock.lock().await;
        let (s, was_running) = {
            let mut g = self.inner.lock().await;
            g.state.routing_mode = p.routing_mode;
            g.fallback_active = false;
            (g.state.clone(), g.proc.is_some())
        };
        self.persist_state(s).await?;
        if was_running {
            self.stop_core_locked(&life).await;
            if let Err(err) = self.start_core_locked(&life).await {
                let msg = err.to_string();
                self.inner.lock().await.last_error = Some(msg);
                let status = self.get_status().await;
                drop(life);
                self.emit_status(&status);
                self.emit_current_groups().await;
                return Err(err);
            }
        }
        let status = self.get_status().await;
        drop(life);
        self.emit_status(&status);
        Ok(to_value(&status))
    }

    /// Handles `proxy.setAutoUpdate` by persisting the scheduled subscription refresh interval.
    pub(super) async fn rpc_set_auto_update(&self, params: Value) -> ControllerResult<Value> {
        let p: SetAutoUpdateParams = parse_params(params)?;
        let s = self
            .mutate_state(|g| g.state.auto_update_hours = p.hours)
            .await;
        self.persist_state(s).await?;
        let status = self.get_status().await;
        self.emit_status(&status);
        Ok(to_value(&status))
    }

    async fn load_group_order(&self, active_sub_id: Option<String>) -> Vec<String> {
        let Some(id) = active_sub_id else {
            return Vec::new();
        };
        let data_dir = self.data_dir.clone();
        tokio::task::spawn_blocking(move || {
            load_subscription_yaml(&data_dir, &id)
                .ok()
                .map(|raw| extract_group_order(&raw))
                .unwrap_or_default()
        })
        .await
        .unwrap_or_default()
    }

    /// Loads current strategy groups from the live Mihomo REST API when running,
    /// or parses static preview groups from the active subscription YAML on disk.
    pub(super) async fn load_current_groups(
        &self,
    ) -> ControllerResult<(Vec<ProxyGroupView>, bool)> {
        let (api, active_sub_id, selected_nodes, include_global) = {
            let guard = self.inner.lock().await;
            (
                guard.api.clone(),
                guard.state.active_subscription_id.clone(),
                guard.state.selected_nodes.clone(),
                guard.state.proxy_mode == ProxyMode::Global,
            )
        };
        let raw_yaml = if let Some(id) = active_sub_id {
            let data_dir = self.data_dir.clone();
            tokio::task::spawn_blocking(move || load_subscription_yaml(&data_dir, &id).ok())
                .await
                .ok()
                .flatten()
        } else {
            None
        };

        if let Some(client) = api {
            let group_order = raw_yaml
                .as_deref()
                .map(extract_group_order)
                .unwrap_or_default();
            let groups = client.list_groups(&group_order, include_global).await?;
            return Ok((groups, true));
        }

        if let Some(yaml) = raw_yaml {
            let groups = parse_static_groups_for_mode(&yaml, &selected_nodes, include_global)?;
            return Ok((groups, false));
        }

        Ok((Vec::new(), false))
    }

    /// Broadcasts `proxy.groupsUpdated` with the latest live or static strategy group views.
    pub(super) async fn emit_current_groups(&self) {
        if let Ok((groups, live)) = self.load_current_groups().await {
            self.emit_groups(groups, live);
        }
    }

    /// Handles `nodes.list` by returning live or static strategy groups and a `live` indicator.
    pub(super) async fn rpc_list_nodes(&self) -> ControllerResult<Value> {
        let (groups, live) = self.load_current_groups().await?;
        Ok(to_value(&NodesListResponse {
            groups,
            live,
            updated_at_ms: now_ms(),
        }))
    }

    /// Handles `nodes.select` by updating the live Mihomo selector (when running) and persisting
    /// the `group -> node` mapping outside [`Self::inner`].
    pub(super) async fn rpc_select_node(&self, params: Value) -> ControllerResult<Value> {
        let p: SelectNodeParams = parse_params(params)?;
        let api = {
            let guard = self.inner.lock().await;
            if guard.api.is_none() && guard.state.active_subscription_id.is_none() {
                return Err(ControllerError::NoActiveSubscription);
            }
            guard.api.clone()
        };
        if let Some(client) = api {
            client.select_node(&p.group, &p.node).await?;
            let _ = client.close_all_connections().await;
        }
        let s = self
            .mutate_state(|g| {
                if g.state.active_subscription_id.is_some() {
                    g.state
                        .selected_nodes
                        .insert(p.group.clone(), p.node.clone());
                }
            })
            .await;
        if s.active_subscription_id.is_some() {
            self.persist_state(s).await?;
        }
        Ok(to_value(&SelectNodeResponse {
            group: p.group,
            selected: p.node,
        }))
    }

    /// Handles `nodes.testDelay` by probing a single node through the live Mihomo controller.
    pub(super) async fn rpc_test_delay(&self, params: Value) -> ControllerResult<Value> {
        let p: TestDelayParams = parse_params(params)?;
        let (url, timeout_ms) = resolve_delay_probe_args(p.url.as_deref(), p.timeout_ms)?;
        let api = self.inner.lock().await.api.clone();
        let client = api.ok_or(ControllerError::CoreNotRunning)?;
        let (delay_ms, error) = match client.test_node_delay(&p.node, url, timeout_ms).await {
            Ok(d) => (d, None),
            Err(e) => (None, Some(e.to_string())),
        };
        Ok(to_value(&TestDelayResponse {
            node: p.node,
            delay_ms,
            error,
        }))
    }

    /// Handles `nodes.testGroupDelay` by probing all nodes in a strategy group concurrently via Mihomo.
    pub(super) async fn rpc_test_group_delay(&self, params: Value) -> ControllerResult<Value> {
        let p: TestGroupDelayParams = parse_params(params)?;
        let (url, timeout_ms) = resolve_delay_probe_args(p.url.as_deref(), p.timeout_ms)?;
        let api = self.inner.lock().await.api.clone();
        let client = api.ok_or(ControllerError::CoreNotRunning)?;
        let delays = client.test_group_delay(&p.group, url, timeout_ms).await?;
        self.emit_current_groups().await;
        Ok(to_value(&TestGroupDelayResponse {
            group: p.group,
            delays,
        }))
    }
}
