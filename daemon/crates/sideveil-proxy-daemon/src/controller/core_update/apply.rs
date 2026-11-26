//! Background download, ELF verification, atomic swap, and automatic rollback task
//! for [`super`] core updates.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use proxy_core::PLUGIN_ID;
use proxy_core::rpc::{CoreUpdateChannel, CoreUpdatePhase};

use super::super::ProxyController;
use crate::updater::download::download_file_streaming;
use crate::updater::github::{apply_mirror_url, fetch_latest_release, select_android_arm64_asset};
use crate::updater::verify::{
    MAX_DECOMPRESSED_BYTES, decompress_gzip_file, verify_binary_dry_run, verify_elf_aarch64,
};
use crate::updater::{CachedReleaseCheck, backup_and_swap_binary, restore_backup_binary};

pub(super) struct UpdateJobSpec {
    pub(super) channel: CoreUpdateChannel,
    pub(super) use_proxy: bool,
    pub(super) mirror_prefix: Option<String>,
    pub(super) download_url: Option<String>,
    pub(super) target_version: Option<String>,
    pub(super) sha256: Option<String>,
}

struct ResolvedDownload {
    url: String,
    target_version: Option<String>,
    expected_sha256: Option<String>,
}

impl ProxyController {
    pub(super) async fn run_core_update_task(self: Arc<Self>, spec: UpdateJobSpec) {
        if let Err((msg, rolled_back)) = self.execute_core_update(spec).await {
            eprintln!("[{PLUGIN_ID}] core update failed (rolled_back={rolled_back}): {msg}");
            let mut st = self.update_state.lock().await;
            st.phase = CoreUpdatePhase::Failed;
            st.rolled_back = rolled_back;
            st.message = Some(msg);
        }
    }

    async fn execute_core_update(
        self: &Arc<Self>,
        spec: UpdateJobSpec,
    ) -> Result<(), (String, bool)> {
        let (running, mixed_port) = {
            let g = self.inner.lock().await;
            (g.proc.is_some(), g.state.mixed_port)
        };
        let resolved = self.resolve_download(&spec, mixed_port, running).await?;
        let downloaded = self
            .download_archive(&resolved, mixed_port, running, spec.use_proxy)
            .await?;
        let verified_ver = self.decompress_and_verify(downloaded).await?;
        self.swap_and_restart_with_rollback(&verified_ver).await?;

        let final_ver = resolved.target_version.unwrap_or(verified_ver);
        let mut st = self.update_state.lock().await;
        st.phase = CoreUpdatePhase::Succeeded;
        st.target_version = Some(final_ver.clone());
        st.rolled_back = false;
        st.message = Some(format!("Updated Mihomo core to {final_ver}"));
        Ok(())
    }

    async fn resolve_download(
        &self,
        spec: &UpdateJobSpec,
        mixed_port: u16,
        running: bool,
    ) -> Result<ResolvedDownload, (String, bool)> {
        if let Some(ref url) = spec.download_url {
            return Ok(ResolvedDownload {
                url: apply_mirror_url(url, spec.mirror_prefix.as_deref()),
                target_version: spec.target_version.clone(),
                expected_sha256: spec.sha256.clone(),
            });
        }
        let release = fetch_latest_release(spec.channel, mixed_port, running, spec.use_proxy)
            .await
            .map_err(|e| (e, false))?;
        let asset = select_android_arm64_asset(&release, spec.channel).ok_or_else(|| {
            (
                format!("no android-arm64-v8 asset found in {}", release.tag_name),
                false,
            )
        })?;
        let cached = CachedReleaseCheck::from_release(
            spec.channel,
            release.published_at,
            release.body,
            asset,
            spec.mirror_prefix.as_deref(),
        );
        let out = ResolvedDownload {
            url: cached.download_url.clone(),
            target_version: Some(cached.latest_version.clone()),
            expected_sha256: cached.sha256.clone(),
        };
        let mut st = self.update_state.lock().await;
        st.last_check = Some(cached);
        st.target_version.clone_from(&out.target_version);
        Ok(out)
    }

    async fn download_archive(
        &self,
        resolved: &ResolvedDownload,
        mixed_port: u16,
        running: bool,
        use_proxy: bool,
    ) -> Result<u64, (String, bool)> {
        {
            let mut st = self.update_state.lock().await;
            st.phase = CoreUpdatePhase::Downloading;
            st.message = Some("Downloading Mihomo release archive".to_owned());
        }
        let gz_path = self.core_paths.staging_gz_path();
        let dl_counter = Arc::clone(&self.update_downloaded_bytes);
        let tot_counter = Arc::clone(&self.update_total_bytes);
        let (downloaded, _sha) = download_file_streaming(
            &resolved.url,
            &gz_path,
            resolved.expected_sha256.as_deref(),
            mixed_port,
            running,
            use_proxy,
            move |dl, tot| {
                dl_counter.store(dl, Ordering::Relaxed);
                if let Some(t) = tot {
                    tot_counter.store(t, Ordering::Relaxed);
                }
            },
        )
        .await
        .map_err(|e| (e, false))?;
        Ok(downloaded)
    }

    async fn decompress_and_verify(&self, downloaded: u64) -> Result<String, (String, bool)> {
        {
            let mut st = self.update_state.lock().await;
            st.phase = CoreUpdatePhase::Verifying;
            st.downloaded_bytes = downloaded;
            st.total_bytes = Some(downloaded);
            st.message = Some("Decompressing and verifying ELF64 aarch64 binary".to_owned());
        }
        let gz_path = self.core_paths.staging_gz_path();
        let bin_path = self.core_paths.staging_bin_path();
        let bin_for_block = bin_path.clone();
        tokio::task::spawn_blocking(move || {
            let res = decompress_gzip_file(&gz_path, &bin_for_block, MAX_DECOMPRESSED_BYTES)
                .and_then(|_| verify_elf_aarch64(&bin_for_block));
            let _ = std::fs::remove_file(&gz_path);
            res
        })
        .await
        .map_err(|e| (e.to_string(), false))?
        .map_err(|e| (e, false))?;

        verify_binary_dry_run(&bin_path).await.map_err(|e| {
            let _ = std::fs::remove_file(&bin_path);
            (e, false)
        })
    }

    async fn swap_and_restart_with_rollback(
        self: &Arc<Self>,
        verified_ver: &str,
    ) -> Result<(), (String, bool)> {
        {
            let mut st = self.update_state.lock().await;
            st.phase = CoreUpdatePhase::Applying;
            st.target_version = Some(verified_ver.to_owned());
            st.message = Some(format!(
                "Applying Mihomo {verified_ver} and verifying health"
            ));
        }

        let life = self.lifecycle_lock.lock().await;
        let was_running = self.inner.lock().await.proc.is_some();
        let had_override = self.core_paths.using_override();
        let paths = self.core_paths.clone();
        let staging_swap = self.core_paths.staging_bin_path();
        tokio::task::spawn_blocking(move || {
            let res = backup_and_swap_binary(&paths, &staging_swap);
            if res.is_err() {
                let _ = std::fs::remove_file(&staging_swap);
            }
            res
        })
        .await
        .map_err(|e| (e.to_string(), false))?
        .map_err(|e| (format!("failed to swap binary: {e}"), false))?;

        if was_running {
            self.stop_core_locked(&life).await;
            if let Err(err) = self.start_core_locked(&life).await {
                let err_msg = err.to_string();
                self.stop_core_locked(&life).await;
                let rb_paths = self.core_paths.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    if had_override && rb_paths.backup_bin.is_file() {
                        let _ = restore_backup_binary(&rb_paths);
                    } else {
                        let _ = std::fs::remove_file(&rb_paths.override_bin);
                    }
                })
                .await;
                self.inner.lock().await.core_version = None;
                if let Err(rb_err) = self.start_core_locked(&life).await {
                    let rb_msg = rb_err.to_string();
                    let state = self
                        .mutate_state(|g| {
                            g.state.enabled = false;
                            g.last_error = Some(rb_msg);
                        })
                        .await;
                    self.persist_state_logged(state, "core update rollback restart failure")
                        .await;
                    let status = self.get_status().await;
                    drop(life);
                    self.emit_status(&status);
                    self.emit_current_groups().await;
                    return Err((
                        format!(
                            "new Mihomo binary failed health check and rollback restart failed: {err_msg}"
                        ),
                        true,
                    ));
                }
                let status = self.get_status().await;
                drop(life);
                self.emit_status(&status);
                return Err((
                    format!("new Mihomo binary failed health check and was rolled back: {err_msg}"),
                    true,
                ));
            }
        } else {
            self.inner.lock().await.core_version = Some(verified_ver.to_owned());
            let status = self.get_status().await;
            self.emit_status(&status);
        }
        drop(life);
        Ok(())
    }
}
