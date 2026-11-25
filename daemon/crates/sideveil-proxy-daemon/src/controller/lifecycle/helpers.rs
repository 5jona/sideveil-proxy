//! Helper utilities for Mihomo core startup, atomic GeoData seeding, TUN activation,
//! and CSPRNG controller secret generation.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::Path;
use std::time::Duration;

use proxy_core::types::RoutingMode;

use super::super::error::{ControllerError, ControllerResult};
use crate::mihomo_api::MihomoApiClient;
use crate::routing::{
    RoutingApplyConfig, TUN_DEVICE, apply_tun_routing, canary_probe, rollback_tun_routing,
    wait_for_tun_interface,
};

const GEODATA_FILES: &[&str] = &["country.mmdb", "geoip.metadb", "geosite.dat", "geoip.dat"];

/// Seeds bundled GeoData files from `<module_dir>/geodata/` into `<data_dir>/runtime/`
/// whenever missing, size-mismatched, or older than the bundled source, using atomic
/// `tmp -> fsync -> rename` replacement.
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
        if should_update_geodata(&src, &dst) {
            let _ = copy_file_atomic(&src, &dst);
        }
    }
}

fn should_update_geodata(src: &Path, dst: &Path) -> bool {
    let Ok(src_meta) = fs::metadata(src) else {
        return false;
    };
    if !src_meta.is_file() || src_meta.len() == 0 {
        return false;
    }
    let Ok(dst_meta) = fs::metadata(dst) else {
        return true;
    };
    if !dst_meta.is_file() || dst_meta.len() == 0 || dst_meta.len() != src_meta.len() {
        return true;
    }
    match (src_meta.modified(), dst_meta.modified()) {
        (Ok(src_mtime), Ok(dst_mtime)) => src_mtime > dst_mtime,
        _ => false,
    }
}

fn copy_file_atomic(src: &Path, dst: &Path) -> io::Result<()> {
    let Some(parent) = dst.parent() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "destination has no parent directory",
        ));
    };
    let file_name = dst
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("geodata");
    let tmp_path = parent.join(format!(".{file_name}.tmp.{}", std::process::id()));

    let write_res = (|| -> io::Result<()> {
        let mut reader = File::open(src)?;
        let mut writer = File::create(&tmp_path)?;
        io::copy(&mut reader, &mut writer)?;
        writer.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp_path, dst) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

/// Automatically switches Mihomo's built-in `GLOBAL` selector away from `DIRECT` to the
/// primary strategy group when `proxyMode == Global`.
pub(in crate::controller) async fn sync_global_selector_if_direct(
    api: &MihomoApiClient,
    group_order: &[String],
) {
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

pub(super) async fn activate_tun_or_fallback(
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

pub(super) async fn replay_selected_nodes(
    api: &MihomoApiClient,
    selections: &BTreeMap<String, String>,
) {
    for (group, node) in selections {
        let _ = api.select_node(group, node).await;
    }
}

pub(super) async fn wait_for_mihomo_ready(
    api: &MihomoApiClient,
    timeout: Duration,
) -> Option<String> {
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
pub(in crate::controller) fn generate_ephemeral_secret() -> ControllerResult<String> {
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

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;

    #[test]
    fn seed_bundled_geodata_updates_on_missing_size_or_newer_mtime() {
        let root = std::env::temp_dir().join(format!("sideveil-geodata-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mod_bin = root.join("mod/bin/mihomo");
        let geo_src = root.join("mod/geodata");
        let work_dir = root.join("runtime");
        fs::create_dir_all(mod_bin.parent().expect("bin parent")).expect("bin dir");
        fs::create_dir_all(&geo_src).expect("geo dir");
        fs::create_dir_all(&work_dir).expect("work dir");

        let src_file = geo_src.join("geosite.dat");
        let dst_file = work_dir.join("geosite.dat");
        fs::write(&src_file, b"v1-data").expect("write v1");

        // 1. Missing destination gets seeded.
        seed_bundled_geodata(&mod_bin, &work_dir);
        assert_eq!(fs::read(&dst_file).expect("read seeded"), b"v1-data");

        // 2. Size change triggers atomic update.
        fs::write(&src_file, b"v2-longer-data").expect("write v2");
        seed_bundled_geodata(&mod_bin, &work_dir);
        assert_eq!(fs::read(&dst_file).expect("read v2"), b"v2-longer-data");

        // 3. Newer source mtime with same length triggers atomic update.
        let older = SystemTime::now() - Duration::from_secs(120);
        File::options()
            .write(true)
            .open(&dst_file)
            .expect("open dst")
            .set_modified(older)
            .expect("set older mtime");
        fs::write(&src_file, b"v3-same-length").expect("write v3");
        seed_bundled_geodata(&mod_bin, &work_dir);
        assert_eq!(fs::read(&dst_file).expect("read v3"), b"v3-same-length");

        let _ = fs::remove_dir_all(&root);
    }
}
