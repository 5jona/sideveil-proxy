//! GitHub Releases API client, Android arm64-v8 asset selection, and mirror validation.

use std::path::Path;
use std::time::Duration;

use proxy_core::rpc::CoreUpdateChannel;
use proxy_core::subscription::validate_subscription_url;
use serde::Deserialize;

use super::download::build_http_client;
use crate::fetcher::bypass_relay::BypassRelay;

const GITHUB_API_STABLE: &str = "https://api.github.com/repos/MetaCubeX/mihomo/releases/latest";
const GITHUB_API_ALPHA: &str =
    "https://api.github.com/repos/MetaCubeX/mihomo/releases/tags/Prerelease-Alpha";
const API_TIMEOUT: Duration = Duration::from_secs(15);

/// Subset of GitHub Release API response used for Mihomo core updates.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct GithubRelease {
    pub(crate) tag_name: String,
    pub(crate) published_at: Option<String>,
    pub(crate) body: Option<String>,
    #[serde(default)]
    pub(crate) assets: Vec<GithubAsset>,
}

/// Subset of GitHub Release Asset API entry.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct GithubAsset {
    pub(crate) name: String,
    pub(crate) size: u64,
    pub(crate) browser_download_url: String,
    #[serde(default)]
    pub(crate) digest: Option<String>,
    #[serde(default)]
    pub(crate) updated_at: Option<String>,
}

/// Matched Android arm64-v8 `.gz` asset extracted from a GitHub release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SelectedAsset {
    pub(crate) version: String,
    pub(crate) name: String,
    pub(crate) size: u64,
    pub(crate) download_url: String,
    pub(crate) sha256: Option<String>,
    pub(crate) updated_at: Option<String>,
}

/// Validates an optional user-supplied GitHub mirror prefix (`http://` or `https://`).
pub(crate) fn validate_mirror_prefix(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    validate_subscription_url(trimmed).map_err(|e| format!("invalid mirrorPrefix: {e}"))?;
    if trimmed.contains('@') {
        return Err("mirrorPrefix must not contain userinfo".to_owned());
    }
    let normalized = if trimmed.ends_with('/') {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/")
    };
    Ok(Some(normalized))
}

/// Prepends a validated mirror prefix to a GitHub release download URL when configured.
pub(crate) fn apply_mirror_url(download_url: &str, mirror_prefix: Option<&str>) -> String {
    match mirror_prefix {
        Some(prefix) if !download_url.starts_with(prefix) => format!("{prefix}{download_url}"),
        _ => download_url.to_owned(),
    }
}

/// Selects the best `mihomo-android-arm64-v8-*.gz` asset from a GitHub release payload.
pub(crate) fn select_android_arm64_asset(
    release: &GithubRelease,
    channel: CoreUpdateChannel,
) -> Option<SelectedAsset> {
    let prefix = "mihomo-android-arm64-v8-";
    let mut candidates: Vec<&GithubAsset> = release
        .assets
        .iter()
        .filter(|a| {
            a.name.starts_with(prefix)
                && Path::new(&a.name)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("gz"))
                && !a.name.contains("compatible")
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }

    let exact_stable = format!("{prefix}{}.gz", release.tag_name);
    let chosen = candidates
        .iter()
        .copied()
        .find(|a| a.name == exact_stable)
        .or_else(|| {
            candidates
                .iter()
                .copied()
                .find(|a| !a.name.contains("-go1"))
        })
        .unwrap_or_else(|| {
            candidates.sort_by_key(|a| a.name.len());
            candidates[0]
        });

    let extracted_version = chosen
        .name
        .strip_prefix(prefix)
        .and_then(|s| s.strip_suffix(".gz"))
        .map(str::to_owned);
    let version = match channel {
        CoreUpdateChannel::Alpha => extracted_version.unwrap_or_else(|| release.tag_name.clone()),
        CoreUpdateChannel::Stable => release.tag_name.clone(),
    };
    let sha256 = chosen
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(str::trim)
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);

    let updated_at = chosen
        .updated_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    Some(SelectedAsset {
        version,
        name: chosen.name.clone(),
        size: chosen.size,
        download_url: chosen.browser_download_url.clone(),
        sha256,
        updated_at,
    })
}

/// Fetches the latest Mihomo release metadata from GitHub (proxy-first with `BypassRelay` fallback).
pub(crate) async fn fetch_latest_release(
    channel: CoreUpdateChannel,
    mixed_port: u16,
    running: bool,
    use_proxy: bool,
) -> Result<GithubRelease, String> {
    let api_url = match channel {
        CoreUpdateChannel::Stable => GITHUB_API_STABLE,
        CoreUpdateChannel::Alpha => GITHUB_API_ALPHA,
    };

    if running && use_proxy {
        let proxy_url = format!("http://127.0.0.1:{mixed_port}");
        match fetch_release_with_proxy(api_url, Some(&proxy_url)).await {
            Ok(rel) => return Ok(rel),
            Err(primary_err) => {
                if let Ok(relay) = BypassRelay::start().await {
                    let direct_res =
                        fetch_release_with_proxy(api_url, Some(&relay.proxy_url())).await;
                    drop(relay);
                    if let Ok(rel) = direct_res {
                        return Ok(rel);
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
        let res = fetch_release_with_proxy(api_url, Some(&relay.proxy_url())).await;
        drop(relay);
        res
    } else {
        fetch_release_with_proxy(api_url, None).await
    }
}

async fn fetch_release_with_proxy(
    api_url: &str,
    proxy_url: Option<&str>,
) -> Result<GithubRelease, String> {
    let client = build_http_client(proxy_url, API_TIMEOUT)?;
    let resp = client
        .get(api_url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("GitHub release request failed: {}", e.without_url()))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("GitHub API returned HTTP {}", status.as_u16()));
    }
    resp.json::<GithubRelease>()
        .await
        .map_err(|e| format!("failed to parse GitHub release JSON: {e}"))
}
