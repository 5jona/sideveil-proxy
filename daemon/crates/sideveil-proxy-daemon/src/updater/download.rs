//! Streaming archive downloader with bounded 64 MiB cap, SHA-256 verification,
//! and proxy-first + `BypassRelay` direct fallback.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use proxy_core::subscription::validate_subscription_url;
use reqwest::{Client, Proxy};
use ring::digest::{Context as DigestContext, SHA256};

use super::verify::{MAX_COMPRESSED_BYTES, encode_hex_lower};
use crate::fetcher::bypass_relay::BypassRelay;

const RELEASE_UA: &str = concat!("sideveil-proxy/", env!("CARGO_PKG_VERSION"));
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);

/// Streams `url` to `dst_gz` while reporting `(downloaded, total)` progress and validating SHA-256.
pub(crate) async fn download_file_streaming<F>(
    url: &str,
    dst_gz: &Path,
    expected_sha256: Option<&str>,
    mixed_port: u16,
    running: bool,
    use_proxy: bool,
    on_progress: F,
) -> Result<(u64, String), String>
where
    F: Fn(u64, Option<u64>) + Send + Sync,
{
    validate_subscription_url(url).map_err(|e| format!("invalid download URL: {e}"))?;

    if running && use_proxy {
        let proxy_url = format!("http://127.0.0.1:{mixed_port}");
        match stream_to_file(url, dst_gz, expected_sha256, Some(&proxy_url), &on_progress).await {
            Ok(res) => return Ok(res),
            Err(primary_err) => {
                if let Ok(relay) = BypassRelay::start().await {
                    let fallback = stream_to_file(
                        url,
                        dst_gz,
                        expected_sha256,
                        Some(&relay.proxy_url()),
                        &on_progress,
                    )
                    .await;
                    drop(relay);
                    if let Ok(res) = fallback {
                        return Ok(res);
                    }
                }
                return Err(primary_err);
            }
        }
    }

    if running {
        let relay = BypassRelay::start()
            .await
            .map_err(|e| format!("failed to start bypass relay: {e}"))?;
        let res = stream_to_file(
            url,
            dst_gz,
            expected_sha256,
            Some(&relay.proxy_url()),
            &on_progress,
        )
        .await;
        drop(relay);
        res
    } else {
        stream_to_file(url, dst_gz, expected_sha256, None, &on_progress).await
    }
}

async fn stream_to_file<F>(
    url: &str,
    dst_gz: &Path,
    expected_sha256: Option<&str>,
    proxy_url: Option<&str>,
    on_progress: &F,
) -> Result<(u64, String), String>
where
    F: Fn(u64, Option<u64>),
{
    let client = build_http_client(proxy_url, DOWNLOAD_TIMEOUT)?;
    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("download request failed: {}", e.without_url()))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("download returned HTTP {}", status.as_u16()));
    }
    let total = resp.content_length();
    if let Some(len) = total
        && len > MAX_COMPRESSED_BYTES
    {
        return Err(format!(
            "archive exceeds {} MiB download limit",
            MAX_COMPRESSED_BYTES / (1024 * 1024)
        ));
    }

    if let Some(parent) = dst_gz.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("create bin dir failed: {e}"))?;
    }
    let mut file = File::create(dst_gz).map_err(|e| format!("create temp archive failed: {e}"))?;
    let mut hasher = DigestContext::new(&SHA256);
    let mut downloaded: u64 = 0;

    loop {
        let chunk = match resp.chunk().await {
            Ok(Some(c)) => c,
            Ok(None) => break,
            Err(e) => {
                let _ = fs::remove_file(dst_gz);
                return Err(format!("download stream failed: {}", e.without_url()));
            }
        };
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > MAX_COMPRESSED_BYTES {
            let _ = fs::remove_file(dst_gz);
            return Err("archive exceeded 64 MiB download limit".to_owned());
        }
        if let Err(e) = file.write_all(&chunk) {
            let _ = fs::remove_file(dst_gz);
            return Err(format!("write archive chunk failed: {e}"));
        }
        hasher.update(&chunk);
        on_progress(downloaded, total);
    }

    if downloaded == 0 {
        let _ = fs::remove_file(dst_gz);
        return Err("downloaded archive is empty".to_owned());
    }
    file.sync_all()
        .map_err(|e| format!("fsync temp archive failed: {e}"))?;

    let actual_hex = encode_hex_lower(hasher.finish().as_ref());
    if let Some(expected) = expected_sha256.map(str::trim).filter(|s| !s.is_empty())
        && !actual_hex.eq_ignore_ascii_case(expected)
    {
        let _ = fs::remove_file(dst_gz);
        return Err(format!(
            "SHA-256 mismatch: expected {expected}, got {actual_hex}"
        ));
    }
    Ok((downloaded, actual_hex))
}

pub(super) fn build_http_client(
    proxy_url: Option<&str>,
    timeout: Duration,
) -> Result<Client, String> {
    let mut builder = Client::builder().user_agent(RELEASE_UA).timeout(timeout);
    if let Some(url) = proxy_url {
        let proxy = Proxy::all(url).map_err(|e| format!("proxy config failed: {e}"))?;
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|e| format!("HTTP client build failed: {e}"))
}
