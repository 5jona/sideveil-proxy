//! Mihomo core update, progress tracking, rollback, and bundled-restore RPC handlers.

mod apply;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use proxy_core::rpc::{CheckCoreUpdateParams, CoreUpdatePhase, StartCoreUpdateParams};
use proxy_core::subscription::validate_subscription_url;
use serde_json::Value;

use self::apply::UpdateJobSpec;
use super::error::{ControllerError, ControllerResult};
use super::{ProxyController, parse_params, to_value};
use crate::updater::github::{
    fetch_latest_release, select_android_arm64_asset, validate_mirror_prefix,
};
use crate::updater::{
    CachedReleaseCheck, detect_versions, remove_override_binary, restore_backup_binary,
};

impl ProxyController {
    /// Handles `core.checkUpdate` by querying GitHub releases and probing installed versions.
    pub(super) async fn rpc_core_check_update(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let p: CheckCoreUpdateParams = if params.is_null() {
            CheckCoreUpdateParams::default()
        } else {
            parse_params(params)?
        };
        let channel = p.channel.unwrap_or_default();
        let mirror = validate_mirror_prefix(p.mirror_prefix.as_deref())
            .map_err(ControllerError::InvalidParams)?;
        let (running, mixed_port, live_version) = {
            let g = self.inner.lock().await;
            (g.proc.is_some(), g.state.mixed_port, g.core_version.clone())
        };
        let use_proxy = p.use_proxy.unwrap_or(running);

        let release = fetch_latest_release(channel, mixed_port, running, use_proxy)
            .await
            .map_err(ControllerError::CoreUpdate)?;
        let asset = select_android_arm64_asset(&release, channel).ok_or_else(|| {
            ControllerError::CoreUpdate(format!(
                "no android-arm64-v8 asset found in release {}",
                release.tag_name
            ))
        })?;
        let cached = CachedReleaseCheck::from_release(
            channel,
            release.published_at,
            release.body,
            asset,
            mirror.as_deref(),
        );
        let (current, bundled) = detect_versions(&self.core_paths, live_version).await;
        if let Some(ref ver) = current {
            self.inner.lock().await.core_version = Some(ver.clone());
        }
        let info = {
            let mut st = self.update_state.lock().await;
            st.channel = channel;
            st.last_check = Some(cached);
            st.build_info(&self.core_paths, current, bundled)
        };
        Ok(to_value(&info))
    }

    /// Handles `core.getUpdateStatus` by snapshotting live progress and core metadata.
    pub(super) async fn rpc_core_get_update_status(self: &Arc<Self>) -> Value {
        let live_version = self.inner.lock().await.core_version.clone();
        let (current, bundled) = detect_versions(&self.core_paths, live_version).await;
        let downloaded = self.update_downloaded_bytes.load(Ordering::Relaxed);
        let total_raw = self.update_total_bytes.load(Ordering::Relaxed);
        let snapshot = {
            let mut st = self.update_state.lock().await;
            if st.phase == CoreUpdatePhase::Downloading {
                st.downloaded_bytes = downloaded;
                if total_raw > 0 {
                    st.total_bytes = Some(total_raw);
                }
            }
            st.snapshot_status(&self.core_paths, current, bundled)
        };
        to_value(&snapshot)
    }

    /// Handles `core.startUpdate` by launching a single serialized background update task.
    pub(super) async fn rpc_core_start_update(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let p: StartCoreUpdateParams = if params.is_null() {
            StartCoreUpdateParams::default()
        } else {
            parse_params(params)?
        };
        let channel = p.channel.unwrap_or_default();
        let mirror_prefix = validate_mirror_prefix(p.mirror_prefix.as_deref())
            .map_err(ControllerError::InvalidParams)?;
        let download_url = p
            .download_url
            .map(|u| u.trim().to_owned())
            .filter(|u| !u.is_empty());
        if let Some(ref url) = download_url {
            validate_subscription_url(url)
                .map_err(|e| ControllerError::InvalidParams(format!("invalid downloadUrl: {e}")))?;
        }
        let running = self.inner.lock().await.proc.is_some();
        let use_proxy = p.use_proxy.unwrap_or(running);

        {
            let mut st = self.update_state.lock().await;
            if st.is_busy() {
                return Err(ControllerError::InvalidParams(
                    "core update is already in progress".to_owned(),
                ));
            }
            st.phase = if download_url.is_some() {
                CoreUpdatePhase::Downloading
            } else {
                CoreUpdatePhase::Checking
            };
            st.channel = channel;
            st.target_version.clone_from(&p.target_version);
            st.downloaded_bytes = 0;
            st.total_bytes = None;
            st.rolled_back = false;
            st.message = Some("Starting Mihomo core update".to_owned());
        }
        self.update_downloaded_bytes.store(0, Ordering::Relaxed);
        self.update_total_bytes.store(0, Ordering::Relaxed);

        let spec = UpdateJobSpec {
            channel,
            use_proxy,
            mirror_prefix,
            download_url,
            target_version: p.target_version,
            sha256: p.sha256,
        };
        let ctrl = Arc::clone(self);
        tokio::spawn(async move {
            ctrl.run_core_update_task(spec).await;
        });

        Ok(self.rpc_core_get_update_status().await)
    }

    /// Handles `core.rollback` by restoring `DATA_DIR/bin/mihomo.bak` and restarting if active.
    pub(super) async fn rpc_core_rollback(self: &Arc<Self>) -> ControllerResult<Value> {
        {
            let mut st = self.update_state.lock().await;
            if st.is_busy() {
                return Err(ControllerError::InvalidParams(
                    "cannot rollback while a core update is in progress".to_owned(),
                ));
            }
            st.phase = CoreUpdatePhase::Applying;
            st.rolled_back = false;
            st.message = Some("Rolling back to previous Mihomo binary".to_owned());
        }

        let res = async {
            let life = self.lifecycle_lock.lock().await;
            let paths = self.core_paths.clone();
            tokio::task::spawn_blocking(move || restore_backup_binary(&paths))
                .await
                .map_err(|e| ControllerError::CoreUpdate(e.to_string()))?
                .map_err(|e| ControllerError::CoreUpdate(e.to_string()))?;
            self.restart_after_binary_change_locked(&life).await
        }
        .await;

        let mut st = self.update_state.lock().await;
        match res {
            Ok(()) => {
                st.phase = CoreUpdatePhase::Idle;
                st.rolled_back = true;
                st.message = Some("Rolled back to previous Mihomo binary".to_owned());
                drop(st);
                Ok(self.rpc_core_get_update_status().await)
            }
            Err(err) => {
                st.phase = CoreUpdatePhase::Failed;
                st.message = Some(err.to_string());
                Err(err)
            }
        }
    }

    /// Handles `core.restoreBundled` by removing the override binary and restarting if active.
    pub(super) async fn rpc_core_restore_bundled(self: &Arc<Self>) -> ControllerResult<Value> {
        {
            let mut st = self.update_state.lock().await;
            if st.is_busy() {
                return Err(ControllerError::InvalidParams(
                    "cannot restore bundled core while an update is in progress".to_owned(),
                ));
            }
            st.phase = CoreUpdatePhase::Applying;
            st.rolled_back = false;
            st.message = Some("Restoring bundled Mihomo binary".to_owned());
        }

        let res = async {
            let life = self.lifecycle_lock.lock().await;
            let paths = self.core_paths.clone();
            tokio::task::spawn_blocking(move || remove_override_binary(&paths))
                .await
                .map_err(|e| ControllerError::CoreUpdate(e.to_string()))?
                .map_err(|e| ControllerError::CoreUpdate(e.to_string()))?;
            self.restart_after_binary_change_locked(&life).await
        }
        .await;

        let mut st = self.update_state.lock().await;
        match res {
            Ok(()) => {
                st.phase = CoreUpdatePhase::Idle;
                st.rolled_back = false;
                st.message = Some("Restored bundled Mihomo binary".to_owned());
                drop(st);
                Ok(self.rpc_core_get_update_status().await)
            }
            Err(err) => {
                st.phase = CoreUpdatePhase::Failed;
                st.message = Some(err.to_string());
                Err(err)
            }
        }
    }

    async fn restart_after_binary_change_locked(
        self: &Arc<Self>,
        life: &tokio::sync::MutexGuard<'_, ()>,
    ) -> ControllerResult<()> {
        let was_running = {
            let mut g = self.inner.lock().await;
            g.core_version = None;
            g.proc.is_some()
        };
        if was_running {
            self.stop_core_locked(life).await;
            if let Err(err) = self.start_core_locked(life).await {
                let msg = err.to_string();
                let state = self
                    .mutate_state(|g| {
                        g.state.enabled = false;
                        g.last_error = Some(msg);
                    })
                    .await;
                self.persist_state_logged(state, "binary change restart failure")
                    .await;
                let status = self.get_status().await;
                self.emit_status(&status);
                self.emit_current_groups().await;
                return Err(err);
            }
        } else {
            let status = self.get_status().await;
            self.emit_status(&status);
        }
        Ok(())
    }
}
