//! Smart auto-toggle RPC handlers and `network.contextChanged` event orchestration.

use std::sync::Arc;

use proxy_core::rpc::{ProxySettingsResponse, UpdateSmartToggleParams};
use serde_json::Value;
use sideveil_protocol::sensor::{NetworkContextSnapshot, NetworkTransportKind};

use super::error::ControllerResult;
use super::{ProxyController, parse_params, to_value};
use crate::mihomo_api::MihomoApiClient;
use crate::smart_toggle::{
    PreviousSmartContext, SmartToggleAction, decide_smart_action, detect_network_environment,
    is_substantive_network_switch, should_reset_manual_override,
};

impl ProxyController {
    /// Handles `proxy.updateSmartToggle` by persisting sanitized smart-toggle rules and
    /// immediately re-evaluating when enabled.
    pub(super) async fn rpc_update_smart_toggle(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let patch: UpdateSmartToggleParams = parse_params(params)?;
        let (state, enabled, has_ctx) = {
            let mut g = self.inner.lock().await;
            g.state.smart_toggle.apply_update(&patch);
            if !g.state.smart_toggle.enabled {
                g.smart_state.auto_paused = false;
                g.manual_override = false;
            }
            (
                g.state.clone(),
                g.state.smart_toggle.enabled,
                g.last_network_context.is_some(),
            )
        };
        self.persist_state(state).await?;

        if enabled && has_ctx {
            self.evaluate_smart_toggle_inner(true).await;
        }
        Ok(to_value(&self.inner.lock().await.snapshot_settings()))
    }

    /// Handles `proxy.evaluateSmartToggle` by explicitly re-probing the current network context.
    pub(super) async fn rpc_evaluate_smart_toggle(self: &Arc<Self>) -> Value {
        let settings = self.evaluate_smart_toggle_inner(true).await;
        to_value(&settings)
    }

    /// Handles inbound `network.contextChanged` system events broadcast from SideVeil Hub.
    pub(crate) async fn on_network_context_changed(
        self: &Arc<Self>,
        snapshot: NetworkContextSnapshot,
    ) {
        {
            let mut g = self.inner.lock().await;
            g.last_network_context = Some(snapshot);
        }
        let _ = self.evaluate_smart_toggle_inner(false).await;
    }

    async fn evaluate_smart_toggle_inner(
        self: &Arc<Self>,
        clear_override: bool,
    ) -> ProxySettingsResponse {
        let (cfg, net_ctx, prev_ctx) = {
            let g = self.inner.lock().await;
            let prev = g
                .last_active_network
                .clone()
                .map(|fingerprint| PreviousSmartContext {
                    environment: g.smart_state.environment,
                    fingerprint,
                });
            (
                g.state.smart_toggle.clone(),
                g.last_network_context.clone(),
                prev,
            )
        };
        let detected = detect_network_environment(&cfg, net_ctx.as_ref(), prev_ctx.as_ref()).await;

        let life = self.lifecycle_lock.lock().await;
        let (action, flush_api) = {
            let mut g = self.inner.lock().await;
            let switched = is_substantive_network_switch(
                g.last_active_network.as_ref(),
                &detected.fingerprint,
            );
            if detected.fingerprint.transport != NetworkTransportKind::None {
                g.last_active_network = Some(detected.fingerprint);
            }
            let env_changed = should_reset_manual_override(
                g.smart_state.environment,
                g.smart_state.current_ssid.as_deref(),
                detected.environment,
                detected.current_ssid.as_deref(),
            );
            if clear_override || env_changed {
                g.manual_override = false;
            }
            g.smart_state.environment = detected.environment;
            g.smart_state.current_ssid = detected.current_ssid;
            g.smart_state.reason = Some(detected.reason);

            let is_running = g.proc.is_some();
            let action = decide_smart_action(
                &g.state.smart_toggle,
                g.smart_state.environment,
                is_running,
                g.smart_state.auto_paused,
                g.manual_override,
            );
            let flush_api = if switched && action == SmartToggleAction::None {
                g.api.clone()
            } else {
                None
            };
            (action, flush_api)
        };

        self.apply_smart_toggle_action_locked(&life, action, flush_api)
            .await;

        let settings = self.inner.lock().await.snapshot_settings();
        drop(life);
        settings
    }

    async fn apply_smart_toggle_action_locked(
        self: &Arc<Self>,
        life: &tokio::sync::MutexGuard<'_, ()>,
        action: SmartToggleAction,
        flush_api: Option<MihomoApiClient>,
    ) {
        match action {
            SmartToggleAction::None => {
                if let Some(client) = flush_api {
                    let _ = client.close_all_connections().await;
                }
            }
            SmartToggleAction::PauseProxy => {
                self.stop_core_locked(life).await;
                let status = {
                    let core_available = self.is_core_available().await;
                    let mut g = self.inner.lock().await;
                    g.smart_state.auto_paused = true;
                    g.fallback_active = false;
                    g.snapshot_status(core_available)
                };
                self.emit_status(&status);
                self.emit_current_groups().await;
            }
            SmartToggleAction::ResumeProxy => {
                let has_sub = self
                    .inner
                    .lock()
                    .await
                    .state
                    .active_subscription_id
                    .is_some();
                if has_sub {
                    self.inner.lock().await.smart_state.auto_paused = false;
                    match self.start_core_locked(life).await {
                        Ok(()) => self.emit_current_groups().await,
                        Err(err) => {
                            let msg = err.to_string();
                            let core_available = self.is_core_available().await;
                            let status = {
                                let mut g = self.inner.lock().await;
                                g.last_error = Some(msg);
                                g.snapshot_status(core_available)
                            };
                            self.emit_status(&status);
                            self.emit_current_groups().await;
                        }
                    }
                }
            }
        }
    }
}
