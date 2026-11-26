//! Mihomo core lifecycle, runtime config synthesis, GeoData seeding, strict TUN activation,
//! and fail-safe rollback.

mod helpers;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use proxy_core::DEFAULT_CONTROLLER_PORT;
use proxy_core::config_gen::{
    ProxySynthesisOptions, RuntimeConfigOptions, synthesize_mihomo_config_with_options,
};
use proxy_core::groups::extract_group_order;
use proxy_core::state::{load_subscription_yaml, write_atomic};
use proxy_core::types::ProxyMode;
use tokio::sync::MutexGuard;

#[cfg(test)]
pub(super) use self::helpers::generate_ephemeral_secret;
pub(super) use self::helpers::sync_global_selector_if_direct;
use self::helpers::{
    activate_tun_strict, replay_selected_nodes, seed_bundled_geodata, wait_for_mihomo_ready,
};
use super::ProxyController;
use super::error::{ControllerError, ControllerResult};
use crate::mihomo_api::MihomoApiClient;
use crate::mihomo_proc::ManagedMihomo;
use crate::routing::{MIHOMO_BYPASS_MARK, TUN_DEVICE, rollback_tun_routing};

const MIHOMO_READY_TIMEOUT: Duration = Duration::from_secs(12);

impl ProxyController {
    /// Spawns a fresh Mihomo process, seeds bundled GeoData, waits for External Controller
    /// readiness, replays saved node selections, and activates TUN policy routing with strict
    /// fail-safe rollback (stopping Mihomo if TUN activation or canary fails).
    pub(super) async fn start_core_locked(
        self: &Arc<Self>,
        life: &MutexGuard<'_, ()>,
    ) -> ControllerResult<()> {
        let active_bin = self.core_paths.active_bin();
        if !self.is_core_available().await {
            return Err(ControllerError::CoreBinaryMissing(active_bin));
        }
        self.stop_core_locked(life).await;

        let (sub_id, proxy_mode, mixed_port, synthesis, routing_cfg, proc_gen) = {
            let mut g = self.inner.lock().await;
            let id = g
                .state
                .active_subscription_id
                .clone()
                .ok_or(ControllerError::NoActiveSubscription)?;
            g.next_generation = g.next_generation.wrapping_add(1);
            (
                id,
                g.state.proxy_mode,
                g.state.mixed_port,
                ProxySynthesisOptions::from_settings(&g.state.advanced, &g.state.app_routing),
                g.routing_apply_config(),
                g.next_generation,
            )
        };

        let secret = self::helpers::generate_ephemeral_secret()?;
        let controller_addr = format!("127.0.0.1:{DEFAULT_CONTROLLER_PORT}");
        let cfg_opts = RuntimeConfigOptions {
            mixed_port,
            controller_addr: controller_addr.clone(),
            controller_secret: secret.clone(),
            proxy_mode,
            tun_device: TUN_DEVICE.to_owned(),
            routing_mark: MIHOMO_BYPASS_MARK,
        };
        let (runtime_cfg_path, group_order) = self
            .write_runtime_config(sub_id, cfg_opts, synthesis)
            .await?;

        let work_dir = self.data_dir.join("runtime");
        let ctrl_weak = Arc::downgrade(self);
        let managed = ManagedMihomo::spawn(
            &active_bin,
            &work_dir,
            &runtime_cfg_path,
            Box::new(move |reason| {
                tokio::spawn(async move {
                    if let Some(ctrl) = ctrl_weak.upgrade() {
                        ctrl.on_unexpected_exit(proc_gen, reason).await;
                    }
                });
            }),
        )
        .map_err(ControllerError::CoreSpawn)?;

        let api = match MihomoApiClient::new(&controller_addr, secret.clone()) {
            Ok(client) => client,
            Err(err) => {
                managed.stop().await;
                return Err(ControllerError::MihomoApi(err));
            }
        };
        let Some(core_version) = wait_for_mihomo_ready(&api, MIHOMO_READY_TIMEOUT).await else {
            let stderr_tail = managed.recent_stderr();
            managed.stop().await;
            return Err(ControllerError::CoreNotReady { stderr_tail });
        };

        let saved_selections = self.inner.lock().await.state.selected_nodes.clone();
        replay_selected_nodes(&api, &saved_selections).await;
        if proxy_mode == ProxyMode::Global {
            sync_global_selector_if_direct(&api, &group_order).await;
        }
        if let Err(err) = activate_tun_strict(mixed_port, &routing_cfg).await {
            managed.stop().await;
            return Err(ControllerError::TunActivationFailed(err));
        }

        let core_available = self.is_core_available().await;
        let status = {
            let mut g = self.inner.lock().await;
            g.proc = Some(managed);
            g.proc_generation = Some(proc_gen);
            g.api = Some(api);
            g.controller_secret = Some(secret);
            g.core_version = Some(core_version);
            g.last_error = None;
            g.last_traffic_sample = None;
            g.snapshot_status(core_available)
        };
        self.emit_status(&status);
        self.emit_current_groups().await;
        Ok(())
    }

    /// Handles unexpected Mihomo process termination, verifying `generation` to ignore stale exits
    /// and rolling back TUN routing immediately so device connectivity is never stranded.
    pub(super) async fn on_unexpected_exit(self: &Arc<Self>, generation: u64, reason: String) {
        let _life = self.lifecycle_lock.lock().await;
        let is_current = {
            let g = self.inner.lock().await;
            g.proc.is_some() && g.proc_generation == Some(generation)
        };
        if !is_current {
            return;
        }

        rollback_tun_routing().await;
        let core_available = self.is_core_available().await;
        let status = {
            let mut g = self.inner.lock().await;
            if g.proc_generation != Some(generation) {
                return;
            }
            g.proc = None;
            g.proc_generation = None;
            g.api = None;
            g.controller_secret = None;
            g.last_traffic_sample = None;
            g.last_error = Some(reason);
            g.snapshot_status(core_available)
        };
        self.emit_status(&status);
        self.emit_current_groups().await;
    }

    /// Synthesizes a fresh `runtime/config.yaml` and hot-reloads the running Mihomo instance.
    pub(super) async fn reload_active_config_locked(
        &self,
        _life: &MutexGuard<'_, ()>,
    ) -> ControllerResult<()> {
        let (sub_id, proxy_mode, mixed_port, synthesis, api, secret) = {
            let g = self.inner.lock().await;
            let id = g
                .state
                .active_subscription_id
                .clone()
                .ok_or(ControllerError::NoActiveSubscription)?;
            (
                id,
                g.state.proxy_mode,
                g.state.mixed_port,
                ProxySynthesisOptions::from_settings(&g.state.advanced, &g.state.app_routing),
                g.api.clone(),
                g.controller_secret.clone(),
            )
        };
        let (Some(client), Some(active_secret)) = (api, secret) else {
            return Ok(());
        };
        let cfg_opts = RuntimeConfigOptions {
            mixed_port,
            controller_addr: format!("127.0.0.1:{DEFAULT_CONTROLLER_PORT}"),
            controller_secret: active_secret,
            proxy_mode,
            tun_device: TUN_DEVICE.to_owned(),
            routing_mark: MIHOMO_BYPASS_MARK,
        };
        let (path, group_order) = self
            .write_runtime_config(sub_id, cfg_opts, synthesis)
            .await?;
        client.reload_config(&path.to_string_lossy()).await?;
        let saved_selections = self.inner.lock().await.state.selected_nodes.clone();
        replay_selected_nodes(&client, &saved_selections).await;
        if proxy_mode == ProxyMode::Global {
            sync_global_selector_if_direct(&client, &group_order).await;
        }
        self.emit_current_groups().await;
        Ok(())
    }

    /// Hot-reapplies TUN iptables/ip6tables rules without restarting Mihomo (used when
    /// `appRouting` or `quicMode` changes while running). On failure, stops Mihomo and rolls back.
    pub(super) async fn reapply_tun_routing_locked(&self, life: &MutexGuard<'_, ()>) {
        let (running, mixed_port, routing_cfg) = {
            let g = self.inner.lock().await;
            (
                g.proc.is_some(),
                g.state.mixed_port,
                g.routing_apply_config(),
            )
        };
        if !running {
            return;
        }
        if let Err(err) = activate_tun_strict(mixed_port, &routing_cfg).await {
            self.stop_core_locked(life).await;
            let msg = ControllerError::TunActivationFailed(err).to_string();
            let state = self
                .mutate_state(|g| {
                    g.state.enabled = false;
                    g.last_error = Some(msg);
                })
                .await;
            self.persist_state_logged(state, "reapply_tun_routing failure")
                .await;
            let status = self.get_status().await;
            self.emit_status(&status);
            self.emit_current_groups().await;
        } else {
            let status = {
                let core_available = self.is_core_available().await;
                let mut g = self.inner.lock().await;
                g.last_error = None;
                g.snapshot_status(core_available)
            };
            self.emit_status(&status);
        }
    }

    async fn write_runtime_config(
        &self,
        sub_id: String,
        opts: RuntimeConfigOptions,
        synthesis: ProxySynthesisOptions,
    ) -> ControllerResult<(PathBuf, Vec<String>)> {
        let data_dir = self.data_dir.clone();
        let geodata_dir = self.core_paths.bundled_geodata_dir.clone();
        tokio::task::spawn_blocking(move || {
            let raw_yaml = load_subscription_yaml(&data_dir, &sub_id)?;
            let group_order = extract_group_order(&raw_yaml);
            let rendered = synthesize_mihomo_config_with_options(&raw_yaml, &opts, &synthesis)?;
            let work_dir = data_dir.join("runtime");
            std::fs::create_dir_all(&work_dir)?;
            seed_bundled_geodata(geodata_dir.as_deref(), &work_dir);
            let cfg_path = work_dir.join("config.yaml");
            write_atomic(&cfg_path, rendered.as_bytes())?;
            Ok((cfg_path, group_order))
        })
        .await
        .map_err(|err| ControllerError::Io(io::Error::other(err.to_string())))?
    }

    /// Rolls back TUN policy routing and stops the running Mihomo child process, if any.
    pub(super) async fn stop_core_locked(&self, _life: &MutexGuard<'_, ()>) {
        rollback_tun_routing().await;
        let proc = {
            let mut g = self.inner.lock().await;
            g.api = None;
            g.controller_secret = None;
            g.proc_generation = None;
            g.last_traffic_sample = None;
            g.proc.take()
        };
        if let Some(managed) = proc {
            managed.stop().await;
        }
    }
}
