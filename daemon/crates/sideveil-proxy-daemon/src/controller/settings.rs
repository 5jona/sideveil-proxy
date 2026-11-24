//! Advanced OpenClash-style configuration and smart auto-toggle RPC handlers for `ProxyController`.

use std::sync::Arc;

use proxy_core::PLUGIN_ID;
use proxy_core::rpc::{
    ProxySettingsResponse, SetAppRoutingParams, ToggleAppPackageParams, UpdateAdvancedConfigParams,
    UpdateSmartToggleParams,
};
use proxy_core::types::{AppRoutingConfig, ProxyAdvancedConfig};
use serde_json::Value;
use sideveil_protocol::sensor::NetworkContextSnapshot;

use super::error::{ControllerError, ControllerResult};
use super::{ProxyController, parse_params, to_value};
use crate::smart_toggle::{SmartToggleAction, decide_smart_action, detect_network_environment};

fn requires_core_restart(before: &ProxyAdvancedConfig, after: &ProxyAdvancedConfig) -> bool {
    before.mixed_port != after.mixed_port
        || before.tun_stack != after.tun_stack
        || before.allow_lan != after.allow_lan
        || before.ipv6 != after.ipv6
}

fn requires_mihomo_reload(before: &ProxyAdvancedConfig, after: &ProxyAdvancedConfig) -> bool {
    before.unified_delay != after.unified_delay
        || before.tcp_concurrent != after.tcp_concurrent
        || before.dns_enhanced_mode != after.dns_enhanced_mode
        || before.sniff_enabled != after.sniff_enabled
        || before.log_level != after.log_level
}

impl ProxyController {
    /// Handles `proxy.getSettings` by returning advanced config, smart-toggle preferences, and live state.
    pub(super) async fn rpc_get_settings(&self) -> Value {
        to_value(&self.inner.lock().await.snapshot_settings())
    }

    /// Handles `proxy.updateAdvancedConfig` by persisting sanitized OpenClash-style options and
    /// hot-reloading or restarting the running Mihomo core when needed.
    pub(super) async fn rpc_update_advanced_config(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let patch: UpdateAdvancedConfigParams = parse_params(params)?;
        let life = self.lifecycle_lock.lock().await;

        let (state, was_running, needs_restart, needs_reload, quic_changed, settings) = {
            let mut g = self.inner.lock().await;
            let before = g.state.advanced.clone();
            g.state.advanced.apply_update(&patch);
            g.state.mixed_port = g.state.advanced.mixed_port;
            let needs_restart = requires_core_restart(&before, &g.state.advanced);
            let needs_reload = requires_mihomo_reload(&before, &g.state.advanced);
            let quic_changed = before.quic_mode != g.state.advanced.quic_mode;
            (
                g.state.clone(),
                g.proc.is_some(),
                needs_restart,
                needs_reload,
                quic_changed,
                g.snapshot_settings(),
            )
        };
        self.persist_state(state).await?;

        if was_running {
            if needs_restart {
                self.stop_core_locked(&life).await;
                self.start_core_locked(&life).await?;
            } else {
                if needs_reload && let Err(err) = self.reload_active_config_locked(&life).await {
                    eprintln!(
                        "[{PLUGIN_ID}] advanced config hot-reload failed, restarting core: {err}"
                    );
                    self.stop_core_locked(&life).await;
                    self.start_core_locked(&life).await?;
                }
                if quic_changed {
                    self.reapply_tun_routing_locked(&life).await;
                }
            }
        }

        let status = self.get_status().await;
        drop(life);
        self.emit_status(&status);
        Ok(to_value(&settings))
    }

    /// Handles `proxy.setAppRouting` by persisting per-app split-tunneling mode/packages
    /// and hot-reapplying TUN routing rules if active.
    pub(super) async fn rpc_set_app_routing(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let p: SetAppRoutingParams = parse_params(params)?;
        let life = self.lifecycle_lock.lock().await;
        let (state, settings) = {
            let mut g = self.inner.lock().await;
            let mut cfg = AppRoutingConfig {
                mode: p.mode,
                packages: p.packages,
            };
            cfg.sanitize();
            g.state.app_routing = cfg;
            (g.state.clone(), g.snapshot_settings())
        };
        self.persist_state(state).await?;
        self.reapply_tun_routing_locked(&life).await;
        drop(life);
        Ok(to_value(&settings))
    }

    /// Handles `proxy.toggleAppPackage` by toggling or explicitly routing a single Android
    /// package name and hot-reapplying TUN routing rules if active.
    pub(super) async fn rpc_toggle_app_package(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let p: ToggleAppPackageParams = parse_params(params)?;
        let pkg = p.package_name.trim();
        if pkg.is_empty() || pkg.chars().any(char::is_whitespace) {
            return Err(ControllerError::InvalidParams(
                "valid Android packageName is required".to_owned(),
            ));
        }
        let life = self.lifecycle_lock.lock().await;
        let (state, settings) = {
            let mut g = self.inner.lock().await;
            g.state.app_routing.toggle_package(pkg, p.routed);
            (g.state.clone(), g.snapshot_settings())
        };
        self.persist_state(state).await?;
        self.reapply_tun_routing_locked(&life).await;
        drop(life);
        Ok(to_value(&settings))
    }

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
        let (cfg, net_ctx) = {
            let g = self.inner.lock().await;
            (g.state.smart_toggle.clone(), g.last_network_context.clone())
        };
        let detected = detect_network_environment(&cfg, net_ctx.as_ref()).await;

        let life = self.lifecycle_lock.lock().await;
        let action = {
            let mut g = self.inner.lock().await;
            let env_changed = g.smart_state.environment != detected.environment
                || g.smart_state.current_ssid != detected.current_ssid;
            if clear_override || env_changed {
                g.manual_override = false;
            }
            g.smart_state.environment = detected.environment;
            g.smart_state.current_ssid = detected.current_ssid;
            g.smart_state.reason = Some(detected.reason);

            let is_running = g.proc.is_some();
            decide_smart_action(
                &g.state.smart_toggle,
                g.smart_state.environment,
                is_running,
                g.smart_state.auto_paused,
                g.manual_override,
            )
        };

        match action {
            SmartToggleAction::None => {}
            SmartToggleAction::PauseProxy => {
                self.stop_core_locked(&life).await;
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
                    if let Err(err) = self.start_core_locked(&life).await {
                        let msg = err.to_string();
                        let core_available = self.is_core_available().await;
                        let status = {
                            let mut g = self.inner.lock().await;
                            g.last_error = Some(msg);
                            g.snapshot_status(core_available)
                        };
                        self.emit_status(&status);
                    }
                }
            }
        }

        let settings = self.inner.lock().await.snapshot_settings();
        drop(life);
        settings
    }
}
