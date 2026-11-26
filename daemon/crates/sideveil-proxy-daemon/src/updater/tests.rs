use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use flate2::Compression;
use flate2::write::GzEncoder;
use proxy_core::rpc::CoreUpdateChannel;

use super::CachedReleaseCheck;
use super::github::{
    GithubAsset, GithubRelease, apply_mirror_url, select_android_arm64_asset,
    validate_mirror_prefix,
};
use super::verify::{
    decompress_gzip_file, is_newer_version, parse_mihomo_version_output, verify_elf_aarch64,
};

fn temp_dir() -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("sideveil-updater-test-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn parse_version_and_semver_comparison() {
    assert_eq!(
        parse_mihomo_version_output("Mihomo Meta v1.19.34 android arm64 with go1.24.0"),
        Some("v1.19.34".to_owned())
    );
    assert_eq!(
        parse_mihomo_version_output("Mihomo Meta alpha-9f8e7d6 linux arm64"),
        Some("alpha-9f8e7d6".to_owned())
    );
    assert_eq!(parse_mihomo_version_output("unrelated output"), None);

    assert!(is_newer_version(Some("v1.19.34"), "v1.19.35"));
    assert!(!is_newer_version(Some("v1.19.34"), "v1.19.34"));
    assert!(!is_newer_version(Some("v1.19.35"), "v1.19.34"));
    assert!(is_newer_version(Some("v1.19.34"), "alpha-123456"));
    assert!(is_newer_version(None, "v1.19.34"));
}

#[test]
fn elf_aarch64_verification_accepts_valid_header_and_rejects_wrong_arch_or_html() {
    let dir = temp_dir();

    let valid = dir.join("valid.elf");
    let mut hdr = [0u8; 64];
    hdr[0..4].copy_from_slice(b"\x7fELF");
    hdr[4] = 2; // ELFCLASS64
    hdr[5] = 1; // ELFDATA2LSB
    hdr[18..20].copy_from_slice(&183u16.to_le_bytes()); // EM_AARCH64
    fs::write(&valid, hdr).expect("write valid elf");
    assert!(verify_elf_aarch64(&valid).is_ok());

    let x86 = dir.join("x86.elf");
    let mut x86_hdr = hdr;
    x86_hdr[18..20].copy_from_slice(&62u16.to_le_bytes()); // EM_X86_64
    fs::write(&x86, x86_hdr).expect("write x86 elf");
    assert!(verify_elf_aarch64(&x86).is_err());

    let html = dir.join("error.html");
    fs::write(&html, b"<html>404 Not Found</html>").expect("write html");
    assert!(verify_elf_aarch64(&html).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn gzip_decompression_roundtrips_and_enforces_size_cap() {
    let dir = temp_dir();
    let gz_path = dir.join("sample.gz");
    let out_path = dir.join("sample.bin");

    let payload = vec![b'A'; 4096];
    {
        let file = fs::File::create(&gz_path).expect("create gz");
        let mut enc = GzEncoder::new(file, Compression::default());
        enc.write_all(&payload).expect("write gz");
        enc.finish().expect("finish gz");
    }

    let size = decompress_gzip_file(&gz_path, &out_path, 8192).expect("decompress ok");
    assert_eq!(size, 4096);
    assert_eq!(fs::read(&out_path).expect("read out"), payload);

    let capped_out = dir.join("capped.bin");
    let err = decompress_gzip_file(&gz_path, &capped_out, 1024).expect_err("cap exceeded");
    assert!(err.contains("safety limit"));
    assert!(!capped_out.exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn select_android_arm64_asset_picks_standard_gz_and_extracts_digest() {
    let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let release = GithubRelease {
        tag_name: "v1.19.35".to_owned(),
        published_at: Some("2026-01-15T08:00:00Z".to_owned()),
        body: Some("Notes".to_owned()),
        assets: vec![
            GithubAsset {
                name: "mihomo-android-arm64-v8-compatible-v1.19.35.gz".to_owned(),
                size: 9_000_000,
                browser_download_url: "https://releases.example.invalid/compat.gz".to_owned(),
                digest: None,
                updated_at: None,
            },
            GithubAsset {
                name: "mihomo-android-arm64-v8-v1.19.35.gz".to_owned(),
                size: 10_000_000,
                browser_download_url: "https://releases.example.invalid/std.gz".to_owned(),
                digest: Some(format!("sha256:{digest}")),
                updated_at: Some("2026-01-15T09:30:00Z".to_owned()),
            },
            GithubAsset {
                name: "mihomo-linux-amd64-v1.19.35.gz".to_owned(),
                size: 11_000_000,
                browser_download_url: "https://releases.example.invalid/amd64.gz".to_owned(),
                digest: None,
                updated_at: None,
            },
        ],
    };

    let selected = select_android_arm64_asset(&release, CoreUpdateChannel::Stable)
        .expect("arm64 asset selected");
    assert_eq!(selected.version, "v1.19.35");
    assert_eq!(selected.name, "mihomo-android-arm64-v8-v1.19.35.gz");
    assert_eq!(selected.sha256.as_deref(), Some(digest));
    assert_eq!(selected.updated_at.as_deref(), Some("2026-01-15T09:30:00Z"));

    let mirror = validate_mirror_prefix(Some("https://mirror.example.invalid"))
        .expect("valid mirror")
        .expect("some mirror");
    assert_eq!(mirror, "https://mirror.example.invalid/");
    assert_eq!(
        apply_mirror_url(&selected.download_url, Some(&mirror)),
        "https://mirror.example.invalid/https://releases.example.invalid/std.gz"
    );
    assert!(validate_mirror_prefix(Some("file:///etc/passwd")).is_err());
    assert!(validate_mirror_prefix(Some("https://user:pass@mirror.example.invalid")).is_err());
}

#[test]
fn rolling_alpha_prefers_asset_updated_at_and_falls_back_to_release_published_at() {
    let raw_alpha_json = r#"{
        "tag_name": "Prerelease-Alpha",
        "published_at": "2024-08-12T17:01:02Z",
        "body": "Alpha rolling build",
        "assets": [
            {
                "name": "mihomo-android-arm64-v8-alpha-abc1234.gz",
                "size": 12345678,
                "browser_download_url": "https://releases.example.invalid/alpha.gz",
                "updated_at": "2026-11-25T14:22:00Z"
            }
        ]
    }"#;
    let alpha_release: GithubRelease =
        serde_json::from_str(raw_alpha_json).expect("deserialize alpha release");
    let alpha_asset =
        select_android_arm64_asset(&alpha_release, CoreUpdateChannel::Alpha).expect("alpha asset");
    let cached_alpha = CachedReleaseCheck::from_release(
        CoreUpdateChannel::Alpha,
        alpha_release.published_at,
        alpha_release.body,
        alpha_asset,
        None,
    );
    assert_eq!(cached_alpha.latest_version, "alpha-abc1234");
    assert_eq!(
        cached_alpha.published_at.as_deref(),
        Some("2026-11-25T14:22:00Z")
    );

    let fallback_release = GithubRelease {
        tag_name: "v1.19.35".to_owned(),
        published_at: Some("2026-01-15T08:00:00Z".to_owned()),
        body: None,
        assets: vec![GithubAsset {
            name: "mihomo-android-arm64-v8-v1.19.35.gz".to_owned(),
            size: 10_000_000,
            browser_download_url: "https://releases.example.invalid/stable.gz".to_owned(),
            digest: None,
            updated_at: None,
        }],
    };
    let stable_asset = select_android_arm64_asset(&fallback_release, CoreUpdateChannel::Stable)
        .expect("stable asset");
    let cached_stable = CachedReleaseCheck::from_release(
        CoreUpdateChannel::Stable,
        fallback_release.published_at,
        fallback_release.body,
        stable_asset,
        None,
    );
    assert_eq!(
        cached_stable.published_at.as_deref(),
        Some("2026-01-15T08:00:00Z")
    );
}
