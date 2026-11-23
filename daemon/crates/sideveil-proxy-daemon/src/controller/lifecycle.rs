//! Mihomo core lifecycle, runtime config synthesis, TUN activation, and fail-safe rollback.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use proxy_core::DEFAULT_CONTROLLER_PORT;
use proxy_core::config_gen::{RuntimeConfigOptions, synthesize_mihomo_config};
use proxy_core::state::{load_subscription_yaml, write_atomic};
use proxy_core::types::{ProxyMode, RoutingMode};

use super::ProxyController;
use crate::mihomo_api::MihomoApiClient;
use crate::mihomo_proc::ManagedMihomo;
use crate::routing::{
    MIHOMO_BYPASS_MARK, TUN_DEVICE, apply_tun_routing, canary_probe, rollback_tun_routing,
    wait_for_tun_interface,
};

impl ProxyController {
    pub(super) async fn start_core(self: &Arc<Self>) -> Result<(), String> {
        if !self.mihomo_bin.is_file() {
            return Err(format!(
                "mihomo binary not found at {}",
                self.mihomo_bin.display()
            ));
        }
        self.stop_core().await;

        let (sub_id, proxy_mode, routing_mode, mixed_port) = {
            let guard = self.inner.lock().await;
            let id = guard
                .state
                .active_subscription_id
                .clone()
                .ok_or_else(|| "no active subscription selected".to_owned())?;
            (
                id,
                guard.state.proxy_mode,
                guard.state.routing_mode,
                guard.state.mixed_port,
            )
        };

        let secret = generate_ephemeral_secret();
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
                    rollback_tun_routing().await;
                    if let Some(ctrl) = ctrl_weak.upgrade() {
                        let mut guard = ctrl.inner.lock().await;
                        guard.proc = None;
                        guard.api = None;
                        guard.controller_secret = None;
                        guard.last_error = Some(reason);
                        guard.fallback_active = true;
                        let status = ctrl.build_status(&guard);
                        drop(guard);
                        ctrl.emit_status(&status);
                        ctrl.emit_current_groups().await;
                    }
                });
            }),
        )
        .map_err(|e| format!("failed to spawn mihomo: {e}"))?;

        let api =
            MihomoApiClient::new(&controller_addr, secret.clone()).map_err(|e| e.to_string())?;
        let core_version = wait_for_mihomo_ready(&api, Duration::from_secs(5)).await?;
        let saved_selections = self.inner.lock().await.state.selected_nodes.clone();
        replay_selected_nodes(&api, &saved_selections).await;

        let mut fallback_active = false;
        let mut last_error = None;
        if routing_mode == RoutingMode::Tun {
            let tun_result = async {
                wait_for_tun_interface(TUN_DEVICE, Duration::from_secs(4)).await?;
                apply_tun_routing(TUN_DEVICE).await?;
                canary_probe(mixed_port).await
            }
            .await;
            if let Err(err) = tun_result {
                rollback_tun_routing().await;
                fallback_active = true;
                last_error = Some(format!("TUN rollback -> local fallback: {err}"));
            }
        }

        let status = {
            let mut guard = self.inner.lock().await;
            guard.proc = Some(managed);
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

    pub(super) async fn reload_active_config(&self) -> Result<(), String> {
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

    pub(super) async fn stop_core(&self) {
        rollback_tun_routing().await;
        let proc = {
            let mut guard = self.inner.lock().await;
            guard.api = None;
            guard.controller_secret = None;
            guard.proc.take()
        };
        if let Some(managed) = proc {
            let _pid = managed.pid();
            managed.stop().await;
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

fn generate_ephemeral_secret() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let pid = std::process::id();
    format!("sv-{pid:x}-{nanos:x}")
}
