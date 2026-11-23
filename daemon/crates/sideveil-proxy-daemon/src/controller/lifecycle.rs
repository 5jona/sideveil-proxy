//! Mihomo core lifecycle, runtime config synthesis, TUN activation, and fail-safe rollback.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use proxy_core::DEFAULT_CONTROLLER_PORT;
use proxy_core::config_gen::{RuntimeConfigOptions, synthesize_mihomo_config};
use proxy_core::state::{load_subscription_yaml, write_atomic};
use proxy_core::types::{ProxyMode, RoutingMode};
use tokio::sync::MutexGuard;

use super::ProxyController;
use crate::mihomo_api::MihomoApiClient;
use crate::mihomo_proc::ManagedMihomo;
use crate::routing::{
    MIHOMO_BYPASS_MARK, TUN_DEVICE, apply_tun_routing, canary_probe, rollback_tun_routing,
    wait_for_tun_interface,
};

impl ProxyController {
    pub(super) async fn start_core_locked(
        self: &Arc<Self>,
        life: &MutexGuard<'_, ()>,
    ) -> Result<(), String> {
        if !self.mihomo_bin.is_file() {
            return Err(format!(
                "mihomo binary not found at {}",
                self.mihomo_bin.display()
            ));
        }
        self.stop_core_locked(life).await;

        let (sub_id, proxy_mode, routing_mode, mixed_port, proc_gen) = {
            let mut guard = self.inner.lock().await;
            let id = guard
                .state
                .active_subscription_id
                .clone()
                .ok_or_else(|| "no active subscription selected".to_owned())?;
            guard.next_generation = guard.next_generation.wrapping_add(1);
            let proc_gen = guard.next_generation;
            (
                id,
                guard.state.proxy_mode,
                guard.state.routing_mode,
                guard.state.mixed_port,
                proc_gen,
            )
        };

        let secret = generate_ephemeral_secret()?;
        let controller_addr = format!("127.0.0.1:{DEFAULT_CONTROLLER_PORT}");
        let runtime_cfg_path = self.write_runtime_config(
            &sub_id,
            proxy_mode,
            routing_mode,
            mixed_port,
            &controller_addr,
            &secret,
        )?;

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
        .map_err(|e| format!("failed to spawn mihomo: {e}"))?;

        let api = match MihomoApiClient::new(&controller_addr, secret.clone()) {
            Ok(client) => client,
            Err(err) => {
                managed.stop().await;
                return Err(err.to_string());
            }
        };
        let core_version = match wait_for_mihomo_ready(&api, Duration::from_secs(5)).await {
            Ok(ver) => ver,
            Err(err) => {
                let tail = managed.recent_stderr();
                managed.stop().await;
                return Err(if tail.is_empty() {
                    err
                } else {
                    format!("{err}; stderr: {tail}")
                });
            }
        };

        let saved_selections = self.inner.lock().await.state.selected_nodes.clone();
        replay_selected_nodes(&api, &saved_selections).await;
        let (fallback_active, last_error) =
            activate_tun_or_fallback(routing_mode, mixed_port).await;

        let status = {
            let mut guard = self.inner.lock().await;
            guard.proc = Some(managed);
            guard.proc_generation = Some(proc_gen);
            guard.api = Some(api);
            guard.controller_secret = Some(secret);
            guard.core_version = Some(core_version);
            guard.fallback_active = fallback_active;
            guard.last_error = last_error;
            self.build_status(&guard)
        };
        self.emit_status(&status);
        self.emit_current_groups().await;
        Ok(())
    }

    pub(super) async fn on_unexpected_exit(self: &Arc<Self>, generation: u64, reason: String) {
        let _life = self.lifecycle_lock.lock().await;
        let is_current = {
            let guard = self.inner.lock().await;
            guard.proc.is_some() && guard.proc_generation == Some(generation)
        };
        if !is_current {
            return;
        }

        rollback_tun_routing().await;
        let status = {
            let mut guard = self.inner.lock().await;
            if guard.proc_generation != Some(generation) {
                return;
            }
            guard.proc = None;
            guard.proc_generation = None;
            guard.api = None;
            guard.controller_secret = None;
            guard.last_error = Some(reason);
            guard.fallback_active = true;
            self.build_status(&guard)
        };
        self.emit_status(&status);
        self.emit_current_groups().await;
    }

    pub(super) async fn reload_active_config_locked(
        &self,
        _life: &MutexGuard<'_, ()>,
    ) -> Result<(), String> {
        let (sub_id, proxy_mode, routing_mode, mixed_port, api, secret) = {
            let guard = self.inner.lock().await;
            let id = guard
                .state
                .active_subscription_id
                .clone()
                .ok_or_else(|| "no active subscription".to_owned())?;
            (
                id,
                guard.state.proxy_mode,
                guard.state.routing_mode,
                guard.state.mixed_port,
                guard.api.clone(),
                guard.controller_secret.clone(),
            )
        };
        let (Some(client), Some(active_secret)) = (api, secret) else {
            return Ok(());
        };
        let controller_addr = format!("127.0.0.1:{DEFAULT_CONTROLLER_PORT}");
        let path = self.write_runtime_config(
            &sub_id,
            proxy_mode,
            routing_mode,
            mixed_port,
            &controller_addr,
            &active_secret,
        )?;
        client
            .reload_config(&path.to_string_lossy())
            .await
            .map_err(|e| e.to_string())?;
        let saved_selections = self.inner.lock().await.state.selected_nodes.clone();
        replay_selected_nodes(&client, &saved_selections).await;
        self.emit_current_groups().await;
        Ok(())
    }

    fn write_runtime_config(
        &self,
        sub_id: &str,
        proxy_mode: ProxyMode,
        routing_mode: RoutingMode,
        mixed_port: u16,
        controller_addr: &str,
        secret: &str,
    ) -> Result<PathBuf, String> {
        let raw_yaml = load_subscription_yaml(&self.data_dir, sub_id).map_err(|e| e.to_string())?;
        let rendered = synthesize_mihomo_config(
            &raw_yaml,
            &RuntimeConfigOptions {
                mixed_port,
                controller_addr: controller_addr.to_owned(),
                controller_secret: secret.to_owned(),
                proxy_mode,
                routing_mode,
                tun_device: TUN_DEVICE.to_owned(),
                routing_mark: MIHOMO_BYPASS_MARK,
            },
        )
        .map_err(|e| e.to_string())?;
        let work_dir = self.data_dir.join("runtime");
        std::fs::create_dir_all(&work_dir).map_err(|e| e.to_string())?;
        let cfg_path = work_dir.join("config.yaml");
        write_atomic(&cfg_path, rendered.as_bytes()).map_err(|e| e.to_string())?;
        Ok(cfg_path)
    }

    pub(super) async fn stop_core_locked(&self, _life: &MutexGuard<'_, ()>) {
        rollback_tun_routing().await;
        let proc = {
            let mut guard = self.inner.lock().await;
            guard.api = None;
            guard.controller_secret = None;
            guard.proc_generation = None;
            guard.proc.take()
        };
        if let Some(managed) = proc {
            let _pid = managed.pid();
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

async fn wait_for_mihomo_ready(api: &MihomoApiClient, timeout: Duration) -> Result<String, String> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if let Ok(ver) = api.get_version().await {
            return Ok(ver);
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("mihomo external controller did not become ready within 5s".to_owned());
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}

fn generate_ephemeral_secret() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(|e| format!("failed to read OS CSPRNG (/dev/urandom): {e}"))?;
    let mut out = String::with_capacity(3 + bytes.len() * 2);
    out.push_str("sv-");
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ephemeral_secret_reads_csprng_and_produces_unique_hex() {
        let s1 = generate_ephemeral_secret().expect("secret 1");
        let s2 = generate_ephemeral_secret().expect("secret 2");
        assert!(s1.starts_with("sv-"));
        assert_eq!(s1.len(), 3 + 48);
        assert!(s1[3..].bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(s1, s2);
    }

    #[tokio::test]
    async fn stale_unexpected_exit_generation_is_strict_noop() {
        let dir = std::env::temp_dir().join(format!(
            "sideveil-proxy-lifecycle-gen-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let ctrl = Arc::new(ProxyController::new(dir.clone(), dir.join("no-mihomo")));
        ctrl.on_unexpected_exit(42, "stale crash".to_owned()).await;
        let status = ctrl.get_status().await;
        assert!(!status.fallback_active);
        assert!(status.last_error.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
