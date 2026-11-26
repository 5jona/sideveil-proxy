//! Mihomo core binary path resolution, version probing, and async update state management.

pub(crate) mod download;
pub(crate) mod github;
#[cfg(test)]
mod tests;
pub(crate) mod verify;

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use proxy_core::rpc::{
    CoreUpdateChannel, CoreUpdateInfo, CoreUpdatePhase, CoreUpdateStatusResponse,
};

use self::github::{SelectedAsset, apply_mirror_url};
use self::verify::{is_newer_version, probe_binary_version};

/// Paths governing bundled, overridden, backup, and staging Mihomo binaries.
#[derive(Debug, Clone)]
pub(crate) struct CoreBinaryPaths {
    pub(crate) bundled_bin: PathBuf,
    pub(crate) bundled_geodata_dir: Option<PathBuf>,
    pub(crate) override_bin: PathBuf,
    pub(crate) backup_bin: PathBuf,
    pub(crate) bin_dir: PathBuf,
}

impl CoreBinaryPaths {
    /// Builds binary paths from `data_dir` and the bundled `mihomo_bin` CLI path.
    pub(crate) fn new(data_dir: &Path, bundled_bin: PathBuf) -> Self {
        let bundled_geodata_dir = bundled_bin
            .parent()
            .and_then(Path::parent)
            .map(|root| root.join("geodata"));
        let bin_dir = data_dir.join("bin");
        let override_bin = bin_dir.join("mihomo");
        let backup_bin = bin_dir.join("mihomo.bak");
        Self {
            bundled_bin,
            bundled_geodata_dir,
            override_bin,
            backup_bin,
            bin_dir,
        }
    }

    /// Returns the active Mihomo binary path (`override_bin` if present, else `bundled_bin`).
    pub(crate) fn active_bin(&self) -> PathBuf {
        if self.override_bin.is_file() {
            self.override_bin.clone()
        } else {
            self.bundled_bin.clone()
        }
    }

    pub(crate) fn using_override(&self) -> bool {
        self.override_bin.is_file()
    }

    pub(crate) fn has_backup(&self) -> bool {
        self.backup_bin.is_file()
    }

    pub(crate) fn staging_gz_path(&self) -> PathBuf {
        self.bin_dir.join(".mihomo.download.gz.tmp")
    }

    pub(crate) fn staging_bin_path(&self) -> PathBuf {
        self.bin_dir.join(".mihomo.new.tmp")
    }
}

/// Cached upstream release check metadata.
#[derive(Debug, Clone)]
pub(crate) struct CachedReleaseCheck {
    pub(crate) channel: CoreUpdateChannel,
    pub(crate) latest_version: String,
    pub(crate) published_at: Option<String>,
    pub(crate) release_notes: Option<String>,
    pub(crate) asset_name: String,
    pub(crate) asset_size: u64,
    pub(crate) download_url: String,
    pub(crate) sha256: Option<String>,
    pub(crate) checked_at_ms: u64,
}

impl CachedReleaseCheck {
    pub(crate) fn from_release(
        channel: CoreUpdateChannel,
        published_at: Option<String>,
        release_notes: Option<String>,
        asset: SelectedAsset,
        mirror_prefix: Option<&str>,
    ) -> Self {
        let effective_published_at = asset.updated_at.or(published_at);
        Self {
            channel,
            latest_version: asset.version,
            published_at: effective_published_at,
            release_notes,
            asset_name: asset.name,
            asset_size: asset.size,
            download_url: apply_mirror_url(&asset.download_url, mirror_prefix),
            sha256: asset.sha256,
            checked_at_ms: now_ms(),
        }
    }
}

/// Mutable state for the Mihomo core update pipeline (guarded by `tokio::sync::Mutex`).
#[derive(Debug)]
pub(crate) struct CoreUpdateState {
    pub(crate) phase: CoreUpdatePhase,
    pub(crate) channel: CoreUpdateChannel,
    pub(crate) target_version: Option<String>,
    pub(crate) downloaded_bytes: u64,
    pub(crate) total_bytes: Option<u64>,
    pub(crate) message: Option<String>,
    pub(crate) rolled_back: bool,
    pub(crate) last_check: Option<CachedReleaseCheck>,
}

impl Default for CoreUpdateState {
    fn default() -> Self {
        Self {
            phase: CoreUpdatePhase::Idle,
            channel: CoreUpdateChannel::Stable,
            target_version: None,
            downloaded_bytes: 0,
            total_bytes: None,
            message: None,
            rolled_back: false,
            last_check: None,
        }
    }
}

impl CoreUpdateState {
    /// Returns `true` when an async update task is currently in flight.
    pub(crate) const fn is_busy(&self) -> bool {
        matches!(
            self.phase,
            CoreUpdatePhase::Checking
                | CoreUpdatePhase::Downloading
                | CoreUpdatePhase::Verifying
                | CoreUpdatePhase::Applying
        )
    }

    /// Builds a [`CoreUpdateInfo`] view combining live/probed binary versions with cached release info.
    pub(crate) fn build_info(
        &self,
        paths: &CoreBinaryPaths,
        current_version: Option<String>,
        bundled_version: Option<String>,
    ) -> CoreUpdateInfo {
        let using_override = paths.using_override();
        let has_backup = paths.has_backup();
        let check = self.last_check.as_ref();
        let update_available =
            check.is_some_and(|c| is_newer_version(current_version.as_deref(), &c.latest_version));
        CoreUpdateInfo {
            current_version,
            bundled_version,
            using_override,
            has_backup,
            channel: check.map_or(self.channel, |c| c.channel),
            latest_version: check.map(|c| c.latest_version.clone()),
            published_at: check.and_then(|c| c.published_at.clone()),
            release_notes: check.and_then(|c| c.release_notes.clone()),
            asset_name: check.map(|c| c.asset_name.clone()),
            asset_size: check.map(|c| c.asset_size),
            download_url: check.map(|c| c.download_url.clone()),
            sha256: check.and_then(|c| c.sha256.clone()),
            update_available,
            checked_at_ms: check.map(|c| c.checked_at_ms),
        }
    }

    /// Snapshots the full [`CoreUpdateStatusResponse`].
    pub(crate) fn snapshot_status(
        &self,
        paths: &CoreBinaryPaths,
        current_version: Option<String>,
        bundled_version: Option<String>,
    ) -> CoreUpdateStatusResponse {
        CoreUpdateStatusResponse {
            phase: self.phase,
            channel: self.channel,
            target_version: self.target_version.clone(),
            downloaded_bytes: self.downloaded_bytes,
            total_bytes: self.total_bytes,
            message: self.message.clone(),
            rolled_back: self.rolled_back,
            info: self.build_info(paths, current_version, bundled_version),
        }
    }
}

/// Probes current active and bundled binary versions asynchronously (reusing `live_version` if known).
pub(crate) async fn detect_versions(
    paths: &CoreBinaryPaths,
    live_version: Option<String>,
) -> (Option<String>, Option<String>) {
    let active_bin = paths.active_bin();
    let same_path = active_bin == paths.bundled_bin;
    let current = match live_version {
        Some(v) => Some(v),
        None => probe_binary_version(&active_bin).await,
    };
    let bundled = if same_path {
        current.clone()
    } else {
        probe_binary_version(&paths.bundled_bin).await
    };
    (current, bundled)
}

fn copy_file_atomic_755(src: &Path, tmp: &Path, dst: &Path) -> io::Result<()> {
    let copy_res = (|| -> io::Result<()> {
        let mut reader = fs::File::open(src)?;
        let mut writer = fs::File::create(tmp)?;
        io::copy(&mut reader, &mut writer)?;
        writer.sync_all()?;
        fs::set_permissions(tmp, fs::Permissions::from_mode(0o755))?;
        Ok(())
    })();
    if let Err(err) = copy_res {
        let _ = fs::remove_file(tmp);
        return Err(err);
    }
    if let Err(err) = fs::rename(tmp, dst) {
        let _ = fs::remove_file(tmp);
        return Err(err);
    }
    Ok(())
}

/// Backs up the active binary to `backup_bin` and atomically swaps `staging_bin` into `override_bin`.
pub(crate) fn backup_and_swap_binary(
    paths: &CoreBinaryPaths,
    staging_bin: &Path,
) -> io::Result<()> {
    fs::create_dir_all(&paths.bin_dir)?;
    let _ = fs::set_permissions(&paths.bin_dir, fs::Permissions::from_mode(0o700));

    let backup_src = if paths.override_bin.is_file() {
        Some(&paths.override_bin)
    } else if paths.bundled_bin.is_file() {
        Some(&paths.bundled_bin)
    } else {
        None
    };
    if let Some(src) = backup_src {
        let tmp_bak = paths.bin_dir.join(".mihomo.bak.tmp");
        copy_file_atomic_755(src, &tmp_bak, &paths.backup_bin)?;
    }

    fs::set_permissions(staging_bin, fs::Permissions::from_mode(0o755))?;
    fs::rename(staging_bin, &paths.override_bin)?;
    Ok(())
}

/// Restores `backup_bin` into `override_bin` atomically.
pub(crate) fn restore_backup_binary(paths: &CoreBinaryPaths) -> io::Result<()> {
    if !paths.backup_bin.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no backup Mihomo binary available for rollback",
        ));
    }
    let tmp = paths.bin_dir.join(".mihomo.restore.tmp");
    copy_file_atomic_755(&paths.backup_bin, &tmp, &paths.override_bin)
}

/// Removes the user override binary (saving it to `backup_bin` first if present).
pub(crate) fn remove_override_binary(paths: &CoreBinaryPaths) -> io::Result<()> {
    if paths.override_bin.is_file() {
        fs::rename(&paths.override_bin, &paths.backup_bin)?;
    }
    Ok(())
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
