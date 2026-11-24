//! Mihomo core lifecycle, runtime config synthesis, GeoData seeding, TUN activation,
//! and fail-safe rollback.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use proxy_core::DEFAULT_CONTROLLER_PORT;
use proxy_core::config_gen::{
    ProxySynthesisOptions, RuntimeConfigOptions, synthesize_mihomo_config_with_options,
};
use proxy_core::groups::extract_group_order;
use proxy_core::state::{load_subscription_yaml, write_atomic};
use proxy_core::types::{ProxyMode, RoutingMode};
use tokio::sync::MutexGuard;

use super::ProxyController;
use super::error::{ControllerError, ControllerResult};
use crate::mihomo_api::MihomoApiClient;
use crate::mihomo_proc::ManagedMihomo;
use crate::routing::{
    MIHOMO_BYPASS_MARK, RoutingApplyConfig, TUN_DEVICE, apply_tun_routing, canary_probe,
    rollback_tun_routing, wait_for_tun_interface,
};

const GEODATA_FILES: &[&str] = &["country.mmdb", "geoip.metadb", "geosite.dat", "geoip.dat"];
const MIHOMO_READY_TIMEOUT: Duration = Duration::from_secs(12);

impl ProxyController {
    /// Spawns a fresh Mihomo process, seeds bundled GeoData, waits for External Controller
    /// readiness, replays saved node selections, and activates TUN policy routing with canary rollback.
    pub(super) async fn start_core_locked(
        self: &Arc<Self>,
        life: &MutexGuard<'_, ()>,
    ) -> ControllerResult<()> {
        if !self.is_core_available().await {
            return Err(ControllerError::CoreBinaryMissing(self.mihomo_bin.clone()));
        }
        self.stop_core_locked(life).await;

        let (sub_id, proxy_mode, routing_mode, mixed_port, synthesis, routing_cfg, proc_gen) = {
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
                g.routing_apply_config(),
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
        let (runtime_cfg_path, group_order) = self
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
        let (fallback_active, last_error) =
            activate_tun_or_fallback(routing_mode, mixed_port, &routing_cfg).await;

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
    /// `appRouting` or `quicMode` changes while TUN mode is active).
    pub(super) async fn reapply_tun_routing_locked(&self, _life: &MutexGuard<'_, ()>) {
        let (running, routing_mode, mixed_port, routing_cfg) = {
            let g = self.inner.lock().await;
            (
                g.proc.is_some(),
                g.state.routing_mode,
                g.state.mixed_port,
                g.routing_apply_config(),
            )
        };
        if !running || routing_mode != RoutingMode::Tun {
            return;
        }
        let (fallback_active, last_error) =
            activate_tun_or_fallback(routing_mode, mixed_port, &routing_cfg).await;
        let core_available = self.is_core_available().await;
        let status = {
            let mut g = self.inner.lock().await;
            g.fallback_active = fallback_active;
            g.last_error = last_error;
            g.snapshot_status(core_available)
        };
        self.emit_status(&status);
    }

    async fn write_runtime_config(
        &self,
        sub_id: String,
        opts: RuntimeConfigOptions,
        synthesis: ProxySynthesisOptions,
    ) -> ControllerResult<(PathBuf, Vec<String>)> {
        let data_dir = self.data_dir.clone();
        let mihomo_bin = self.mihomo_bin.clone();
        tokio::task::spawn_blocking(move || {
            let raw_yaml = load_subscription_yaml(&data_dir, &sub_id)?;
            let group_order = extract_group_order(&raw_yaml);
            let rendered = synthesize_mihomo_config_with_options(&raw_yaml, &opts, &synthesis)?;
            let work_dir = data_dir.join("runtime");
            std::fs::create_dir_all(&work_dir)?;
            seed_bundled_geodata(&mihomo_bin, &work_dir);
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

/// Seeds bundled GeoData files from `<module_dir>/geodata/` into `<data_dir>/runtime/` if missing.
pub(super) fn seed_bundled_geodata(mihomo_bin: &Path, work_dir: &Path) {
    let Some(geodata_dir) = mihomo_bin
        .parent()
        .and_then(Path::parent)
        .map(|root| root.join("geodata"))
    else {
        return;
    };
    if !geodata_dir.is_dir() {
        return;
    }
    for name in GEODATA_FILES {
        let src = geodata_dir.join(name);
        let dst = work_dir.join(name);
        let dst_ok = std::fs::metadata(&dst).is_ok_and(|m| m.is_file() && m.len() > 0);
        if !dst_ok && src.is_file() {
            let _ = std::fs::copy(&src, &dst);
        }
    }
}

/// Automatically switches Mihomo's built-in `GLOBAL` selector away from `DIRECT` to the
/// primary strategy group when `proxyMode == Global`.
pub(super) async fn sync_global_selector_if_direct(api: &MihomoApiClient, group_order: &[String]) {
    let Ok(groups) = api.list_groups(group_order, true).await else {
        return;
    };
    let Some(global_group) = groups.iter().find(|g| g.name == "GLOBAL") else {
        return;
    };
    if !global_group.selected.is_empty() && global_group.selected != "DIRECT" {
        return;
    }
    let candidate = groups
        .iter()
        .find(|g| g.name != "GLOBAL" && g.selectable)
        .or_else(|| groups.iter().find(|g| g.name != "GLOBAL"))
        .map(|g| g.name.as_str())
        .or_else(|| {
            global_group
                .nodes
                .iter()
                .map(|n| n.name.as_str())
                .find(|name| *name != "DIRECT" && *name != "REJECT")
        });
    if let Some(target) = candidate {
        let _ = api.select_node("GLOBAL", target).await;
    }
}

async fn activate_tun_or_fallback(
    routing_mode: RoutingMode,
    mixed_port: u16,
    routing_cfg: &RoutingApplyConfig,
) -> (bool, Option<String>) {
    if routing_mode != RoutingMode::Tun {
        return (false, None);
    }
    let tun_result = async {
        wait_for_tun_interface(TUN_DEVICE, Duration::from_secs(4)).await?;
        apply_tun_routing(TUN_DEVICE, routing_cfg).await?;
        canary_probe(TUN_DEVICE, mixed_port).await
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
