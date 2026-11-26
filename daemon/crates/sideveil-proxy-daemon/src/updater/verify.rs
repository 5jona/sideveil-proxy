//! Pure-Rust gzip decompression, ELF64 AArch64 header verification, and `mihomo -v` version probing.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use flate2::read::GzDecoder;
use tokio::process::Command;

/// Maximum compressed `.gz` download size (64 MiB).
pub(crate) const MAX_COMPRESSED_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum decompressed Mihomo ELF binary size (128 MiB).
pub(crate) const MAX_DECOMPRESSED_BYTES: u64 = 128 * 1024 * 1024;

const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;
const EM_AARCH64: u16 = 183;

/// Formats a raw digest slice as lowercase hexadecimal.
pub(crate) fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Decompresses `src_gz` into `dst_bin` with an exact `max_bytes` ceiling, `fsync`, and `0755`.
pub(crate) fn decompress_gzip_file(
    src_gz: &Path,
    dst_bin: &Path,
    max_bytes: u64,
) -> Result<u64, String> {
    if let Some(parent) = dst_bin.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("create bin dir failed: {e}"))?;
    }
    let src = File::open(src_gz).map_err(|e| format!("open gzip archive failed: {e}"))?;
    let mut decoder = GzDecoder::new(src);
    let mut out =
        File::create(dst_bin).map_err(|e| format!("create staging binary failed: {e}"))?;

    let mut buf = vec![0u8; 32 * 1024].into_boxed_slice();
    let mut written: u64 = 0;
    loop {
        let n = decoder
            .read(&mut buf)
            .map_err(|e| format!("gzip decompression failed: {e}"))?;
        if n == 0 {
            break;
        }
        written = written.saturating_add(n as u64);
        if written > max_bytes {
            let _ = fs::remove_file(dst_bin);
            return Err(format!(
                "decompressed binary exceeds {} MiB safety limit",
                max_bytes / (1024 * 1024)
            ));
        }
        out.write_all(&buf[..n])
            .map_err(|e| format!("write staging binary failed: {e}"))?;
    }
    if written == 0 {
        let _ = fs::remove_file(dst_bin);
        return Err("decompressed binary is empty".to_owned());
    }
    out.sync_all()
        .map_err(|e| format!("fsync staging binary failed: {e}"))?;
    fs::set_permissions(dst_bin, fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("chmod staging binary failed: {e}"))?;
    Ok(written)
}

/// Validates that `path` starts with a valid little-endian ELF64 `EM_AARCH64` header.
pub(crate) fn verify_elf_aarch64(path: &Path) -> Result<(), String> {
    let mut file =
        File::open(path).map_err(|e| format!("open binary for ELF check failed: {e}"))?;
    let mut hdr = [0u8; 20];
    file.read_exact(&mut hdr)
        .map_err(|e| format!("binary too small for ELF header: {e}"))?;
    if hdr[0..4] != ELF_MAGIC {
        return Err("file is not an ELF binary (invalid magic)".to_owned());
    }
    if hdr[4] != ELFCLASS64 {
        return Err(format!("expected 64-bit ELF (class 2), got {}", hdr[4]));
    }
    if hdr[5] != ELFDATA2LSB {
        return Err(format!("expected little-endian ELF, got data={}", hdr[5]));
    }
    let machine = u16::from_le_bytes([hdr[18], hdr[19]]);
    if machine != EM_AARCH64 {
        return Err(format!(
            "expected aarch64 ELF (e_machine={EM_AARCH64}), got {machine}"
        ));
    }
    Ok(())
}

/// Parses a Mihomo version token (e.g. `v1.19.34` or `alpha-abc1234`) from `mihomo -v` output.
pub(crate) fn parse_mihomo_version_output(raw: &str) -> Option<String> {
    let first_line = raw.lines().find(|line| !line.trim().is_empty())?.trim();
    for token in first_line.split_whitespace() {
        let clean = token.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')' | '"'));
        if is_version_token(clean) {
            return Some(clean.to_owned());
        }
    }
    None
}

fn is_version_token(tok: &str) -> bool {
    if let Some(rest) = tok.strip_prefix('v') {
        return rest.chars().next().is_some_and(|c| c.is_ascii_digit()) && rest.contains('.');
    }
    if let Some(rest) = tok.strip_prefix("alpha-") {
        return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    }
    false
}

/// Executes `<bin> -v` with a 3s timeout and returns the parsed Mihomo version string.
pub(crate) async fn probe_binary_version(bin: &Path) -> Option<String> {
    if !bin.is_file() {
        return None;
    }
    let mut cmd = Command::new(bin);
    cmd.arg("-v").kill_on_drop(true);
    let output = tokio::time::timeout(VERSION_PROBE_TIMEOUT, cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_mihomo_version_output(&stdout).or_else(|| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        parse_mihomo_version_output(&stderr)
    })
}

/// Runs a dry-run `<bin> -v` check and verifies the binary exits cleanly and identifies as Mihomo.
pub(crate) async fn verify_binary_dry_run(bin: &Path) -> Result<String, String> {
    let mut cmd = Command::new(bin);
    cmd.arg("-v").kill_on_drop(true);
    let output = tokio::time::timeout(VERSION_PROBE_TIMEOUT, cmd.output())
        .await
        .map_err(|_| "new binary dry-run (-v) timed out after 3s".to_owned())?
        .map_err(|e| format!("failed to execute new binary (-v): {e}"))?;
    if !output.status.success() {
        let err_text = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(format!(
            "new binary exited with {} ({err_text})",
            output.status
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}\n{stderr}");
    if !combined.to_ascii_lowercase().contains("mihomo") {
        return Err("binary -v output did not identify as Mihomo".to_owned());
    }
    parse_mihomo_version_output(&combined)
        .ok_or_else(|| "unable to parse Mihomo version from binary -v output".to_owned())
}

/// Returns `true` when `latest` represents an upgrade over `current`.
pub(crate) fn is_newer_version(current: Option<&str>, latest: &str) -> bool {
    let latest_clean = latest.trim();
    if latest_clean.is_empty() {
        return false;
    }
    let Some(cur_clean) = current.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    if cur_clean == latest_clean {
        return false;
    }
    if let (Some(cur_v), Some(lat_v)) = (
        parse_semver_tuple(cur_clean),
        parse_semver_tuple(latest_clean),
    ) {
        return lat_v > cur_v;
    }
    true
}

fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let stripped = raw.strip_prefix('v').unwrap_or(raw);
    let core = stripped.split('-').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}
