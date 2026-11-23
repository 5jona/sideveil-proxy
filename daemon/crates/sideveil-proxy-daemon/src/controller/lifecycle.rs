//! Mihomo core lifecycle, runtime config synthesis, TUN activation, and fail-safe rollback.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use proxy_core::DEFAULT_CONTROLLER_PORT;
use proxy_core::config_gen::{
    ProxySynthesisOptions, RuntimeConfigOptions, synthesize_mihomo_config_with_options,
};
use proxy_core::state::{load_subscription_yaml, write_atomic};
use proxy_core::types::RoutingMode;
use tokio::sync::MutexGuard;

use super::ProxyController;
use super::error::{ControllerError, ControllerResult};
use crate::mihomo_api::MihomoApiClient;
use crate::mihomo_proc::ManagedMihomo;
use crate::routing::{
    MIHOMO_BYPASS_MARK, TUN_DEVICE, apply_tun_routing, canary_probe, rollback_tun_routing,
    wait_for_tun_interface,
};

impl ProxyController {
    /// Spawns a fresh Mihomo process, waits for External Controller readiness, replays saved node
    /// selections, and activates TUN policy routing with automatic canary rollback.
    pub(super) async fn start_core_locked(
        self: &Arc<Self>,
        life: &MutexGuard<'_, ()>,
    ) -> ControllerResult<()> {
        if !self.is_core_available().await {
            return Err(ControllerError::CoreBinaryMissing(self.mihomo_bin.clone()));
        }
        self.stop_core_locked(life).await;

        let (sub_id, proxy_mode, routing_mode, mixed_port, synthesis, proc_gen) = {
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
                g.state.routing_mode,
                g.state.mixed_port,
                ProxySynthesisOptions::from_advanced(&g.state.advanced),
                g.next_generation,
            )
        };

        let secret = generate_ephemeral_secret()?;
        let controller_addr = format!("127.0.0.1:{DEFAULT_CONTROLLER_PORT}");
        let cfg_opts = RuntimeConfigOptions {
            mixed_port,
            controller_addr: controller_addr.clone(),
            controller_secret: secret.clone(),
            proxy_mode,
            routing_mode,
            tun_device: TUN_DEVICE.to_owned(),
            routing_mark: MIHOMO_BYPASS_MARK,
        };
        let runtime_cfg_path = self
            .write_runtime_config(sub_id, cfg_opts, synthesis)
            .await?;

        let work_dir = self.data_dir.join("runtime");
        let ctrl_weak = Arc::downgrade(self);
        let managed = ManagedMihomo::spawn(
            &self.mihomo_bin,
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
        let Some(core_version) = wait_for_mihomo_ready(&api, Duration::from_secs(5)).await else {
            let stderr_tail = managed.recent_stderr();
            managed.stop().await;
            return Err(ControllerError::CoreNotReady { stderr_tail });
        };

        let saved_selections = self.inner.lock().await.state.selected_nodes.clone();
        replay_selected_nodes(&api, &saved_selections).await;
        let (fallback_active, last_error) =
            activate_tun_or_fallback(routing_mode, mixed_port).await;

        let core_available = self.is_core_available().await;
        let status = {
            let mut g = self.inner.lock().await;
            g.proc = Some(managed);
            g.proc_generation = Some(proc_gen);
            g.api = Some(api);
            g.controller_secret = Some(secret);
            g.core_version = Some(core_version);
            g.fallback_active = fallback_active;
            g.last_error = last_error;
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
            g.last_error = Some(reason);
            g.fallback_active = true;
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
        let (sub_id, proxy_mode, routing_mode, mixed_port, synthesis, api, secret) = {
            let g = self.inner.lock().await;
            let id = g
                .state
                .active_subscription_id
                .clone()
                .ok_or(ControllerError::NoActiveSubscription)?;
            (
                id,
                g.state.proxy_mode,
                g.state.routing_mode,
                g.state.mixed_port,
                ProxySynthesisOptions::from_advanced(&g.state.advanced),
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
            routing_mode,
            tun_device: TUN_DEVICE.to_owned(),
            routing_mark: MIHOMO_BYPASS_MARK,
        };
        let path = self
            .write_runtime_config(sub_id, cfg_opts, synthesis)
            .await?;
        client.reload_config(&path.to_string_lossy()).await?;
        let saved_selections = self.inner.lock().await.state.selected_nodes.clone();
        replay_selected_nodes(&client, &saved_selections).await;
        self.emit_current_groups().await;
        Ok(())
    }

    async fn write_runtime_config(
        &self,
        sub_id: String,
        opts: RuntimeConfigOptions,
        synthesis: ProxySynthesisOptions,
    ) -> ControllerResult<PathBuf> {
        let data_dir = self.data_dir.clone();
        tokio::task::spawn_blocking(move || {
            let raw_yaml = load_subscription_yaml(&data_dir, &sub_id)?;
            let rendered = synthesize_mihomo_config_with_options(&raw_yaml, &opts, &synthesis)?;
            let work_dir = data_dir.join("runtime");
            std::fs::create_dir_all(&work_dir)?;
            let cfg_path = work_dir.join("config.yaml");
            write_atomic(&cfg_path, rendered.as_bytes())?;
            Ok(cfg_path)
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
            g.proc.take()
        };
        if let Some(managed) = proc {
            managed.stop().await;
        }
    }
}

async fn activate_tun_or_fallback(
    routing_mode: RoutingMode,
    mixed_port: u16,
) -> (bool, Option<String>) {
    if routing_mode != RoutingMode::Tun {
        return (false, None);
    }
    let tun_result = async {
        wait_for_tun_interface(TUN_DEVICE, Duration::from_secs(4)).await?;
        apply_tun_routing(TUN_DEVICE).await?;
        canary_probe(mixed_port).await
    }
    .await;
    match tun_result {
        Ok(()) => (false, None),
        Err(err) => {
            rollback_tun_routing().await;
            (true, Some(format!("TUN rollback -> local fallback: {err}")))
        }
    }
}

async fn replay_selected_nodes(api: &MihomoApiClient, selections: &BTreeMap<String, String>) {
    for (group, node) in selections {
        let _ = api.select_node(group, node).await;
    }
}

async fn wait_for_mihomo_ready(api: &MihomoApiClient, timeout: Duration) -> Option<String> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if let Ok(ver) = api.get_version().await {
            return Some(ver);
        }
        if tokio::time::Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}

/// Generates a 192-bit OS CSPRNG hex bearer token (`sv-<48_hex>`) from `/dev/urandom`.
pub(super) fn generate_ephemeral_secret() -> ControllerResult<String> {
    let mut bytes = [0u8; 24];
    File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(ControllerError::Csprng)?;
    let mut out = String::with_capacity(3 + bytes.len() * 2);
    out.push_str("sv-");
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    Ok(out)
}
