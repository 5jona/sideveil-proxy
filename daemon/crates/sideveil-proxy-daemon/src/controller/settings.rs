//! Advanced Mihomo configuration and per-app split-tunnel RPC handlers for `ProxyController`.

use std::sync::Arc;

use proxy_core::PLUGIN_ID;
use proxy_core::config_gen::is_split_tunnel_active;
use proxy_core::rpc::{SetAppRoutingParams, ToggleAppPackageParams, UpdateAdvancedConfigParams};
use proxy_core::types::{AppRoutingConfig, ProxyAdvancedConfig};
use serde_json::Value;

use super::error::{ControllerError, ControllerResult};
use super::{ProxyController, parse_params, to_value};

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
    /// Handles `proxy.getSettings` by returning advanced config and per-app routing settings.
    pub(super) async fn rpc_get_settings(&self) -> Value {
        to_value(&self.inner.lock().await.snapshot_settings())
    }

    /// Handles `proxy.updateAdvancedConfig` by persisting sanitized Mihomo core options and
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
            let mut do_restart = needs_restart;
            if !do_restart
                && needs_reload
                && let Err(err) = self.reload_active_config_locked(&life).await
            {
                eprintln!(
                    "[{PLUGIN_ID}] advanced config hot-reload failed, restarting core: {err}"
                );
                do_restart = true;
            }
            if do_restart {
                self.stop_core_locked(&life).await;
                if let Err(err) = self.start_core_locked(&life).await {
                    let msg = err.to_string();
                    let rb = self
                        .mutate_state(|g| {
                            g.state.enabled = false;
                            g.last_error = Some(msg);
                        })
                        .await;
                    self.persist_state_logged(rb, "updateAdvancedConfig restart failure")
                        .await;
                    let status = self.get_status().await;
                    drop(life);
                    self.emit_status(&status);
                    self.emit_current_groups().await;
                    return Err(err);
                }
            } else if quic_changed {
                self.reapply_tun_routing_locked(&life).await;
            }
        }

        let status = self.get_status().await;
        drop(life);
        self.emit_status(&status);
        Ok(to_value(&settings))
    }

    /// Handles `proxy.setAppRouting` by persisting per-app split-tunneling mode/packages,
    /// reloading Mihomo when effective DNS mode flips (`fake-ip <-> redir-host`), and
    /// hot-reapplying TUN routing rules if active.
    pub(super) async fn rpc_set_app_routing(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let p: SetAppRoutingParams = parse_params(params)?;
        let life = self.lifecycle_lock.lock().await;
        let (state, was_running, split_toggled, settings) = {
            let mut g = self.inner.lock().await;
            let split_before = is_split_tunnel_active(&g.state.app_routing);
            let mut cfg = AppRoutingConfig {
                mode: p.mode,
                packages: p.packages,
            };
            cfg.sanitize();
            g.state.app_routing = cfg;
            let split_after = is_split_tunnel_active(&g.state.app_routing);
            (
                g.state.clone(),
                g.proc.is_some(),
                split_before != split_after,
                g.snapshot_settings(),
            )
        };
        self.persist_state(state).await?;
        self.apply_split_tunnel_runtime_locked(&life, was_running, split_toggled)
            .await?;
        drop(life);
        Ok(to_value(&settings))
    }

    /// Handles `proxy.toggleAppPackage` by toggling or explicitly routing a single Android
    /// package name, reloading Mihomo when effective DNS mode flips, and reapplying TUN rules.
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
        let (state, was_running, split_toggled, settings) = {
            let mut g = self.inner.lock().await;
            let split_before = is_split_tunnel_active(&g.state.app_routing);
            g.state.app_routing.toggle_package(pkg, p.routed);
            let split_after = is_split_tunnel_active(&g.state.app_routing);
            (
                g.state.clone(),
                g.proc.is_some(),
                split_before != split_after,
                g.snapshot_settings(),
            )
        };
        self.persist_state(state).await?;
        self.apply_split_tunnel_runtime_locked(&life, was_running, split_toggled)
            .await?;
        drop(life);
        Ok(to_value(&settings))
    }

    async fn apply_split_tunnel_runtime_locked(
        self: &Arc<Self>,
        life: &tokio::sync::MutexGuard<'_, ()>,
        was_running: bool,
        split_toggled: bool,
    ) -> ControllerResult<()> {
        if !was_running {
            return Ok(());
        }
        if split_toggled && let Err(err) = self.reload_active_config_locked(life).await {
            eprintln!("[{PLUGIN_ID}] split-tunnel DNS hot-reload failed, restarting core: {err}");
            self.stop_core_locked(life).await;
            if let Err(start_err) = self.start_core_locked(life).await {
                let msg = start_err.to_string();
                let rb = self
                    .mutate_state(|g| {
                        g.state.enabled = false;
                        g.last_error = Some(msg);
                    })
                    .await;
                self.persist_state_logged(rb, "split-tunnel restart failure")
                    .await;
                let status = self.get_status().await;
                self.emit_status(&status);
                self.emit_current_groups().await;
                return Err(start_err);
            }
            return Ok(());
        }
        self.reapply_tun_routing_locked(life).await;
        Ok(())
    }
}
