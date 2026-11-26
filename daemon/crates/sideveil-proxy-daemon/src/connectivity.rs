//! Concurrent multi-site reachability testing and direct-vs-proxy egress IP lookup.

pub(crate) mod egress;
pub(crate) mod fcm;
mod targets;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use proxy_core::rpc::{
    ConnectivityTestResponse, SiteProbeCategory, SiteProbeItem, SiteProbeStatus,
};
use reqwest::header::LOCATION;
use reqwest::redirect::Policy;
use reqwest::{Client, Proxy, Url};

use self::fcm::{FCM_PROBE_TIMEOUT, FcmProbeFailure, probe_fcm_over_proxy};
use self::targets::{CN_FALLBACK, CN_PRIMARY, PROXY_TARGETS, ProxySiteTarget};
#[cfg(test)]
use self::targets::{
    classify_2xx_or_3xx, classify_204_or_200, classify_claude_status, classify_netflix_status,
    classify_openai_status,
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PROBE_REDIRECTS: usize = 3;
// Desktop Chrome UA avoids mobile app deep-link (`nflx://`/`intent://`) redirects on Netflix.
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Runs the 8-target multi-site connectivity matrix concurrently with bounded timeouts.
pub(crate) async fn run_connectivity_test(
    mixed_port: u16,
    running: bool,
) -> ConnectivityTestResponse {
    let proxy_client = if running {
        build_http_client(Some(mixed_port)).ok()
    } else {
        None
    };
    let direct_client = build_http_client(None).ok();

    let (cn_direct, google, github, youtube, openai, claude, netflix, fcm) = tokio::join!(
        probe_cn_direct(proxy_client.as_ref().or(direct_client.as_ref())),
        probe_proxy_target(proxy_client.as_ref(), running, &PROXY_TARGETS[0]),
        probe_proxy_target(proxy_client.as_ref(), running, &PROXY_TARGETS[1]),
        probe_proxy_target(proxy_client.as_ref(), running, &PROXY_TARGETS[2]),
        probe_proxy_target(proxy_client.as_ref(), running, &PROXY_TARGETS[3]),
        probe_proxy_target(proxy_client.as_ref(), running, &PROXY_TARGETS[4]),
        probe_proxy_target(proxy_client.as_ref(), running, &PROXY_TARGETS[5]),
        probe_fcm_site(mixed_port, running),
    );

    ConnectivityTestResponse {
        checked_at_ms: now_ms(),
        proxy_running: running,
        sites: vec![
            cn_direct, google, github, youtube, openai, claude, netflix, fcm,
        ],
    }
}

fn build_http_client(mixed_port: Option<u16>) -> Result<Client, reqwest::Error> {
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .timeout(PROBE_TIMEOUT)
        .redirect(Policy::none());
    if let Some(port) = mixed_port {
        builder = builder.proxy(Proxy::all(format!("http://127.0.0.1:{port}"))?);
    } else {
        builder = builder.no_proxy();
    }
    builder.build()
}

async fn probe_cn_direct(client: Option<&Client>) -> SiteProbeItem {
    let Some(client) = client else {
        return failed_target(&CN_PRIMARY, None, "HTTP client init failed");
    };
    let primary = execute_http_probe(client, &CN_PRIMARY).await;
    if primary.status == SiteProbeStatus::Ok {
        return primary;
    }
    execute_http_probe(client, &CN_FALLBACK).await
}

async fn probe_proxy_target(
    client: Option<&Client>,
    running: bool,
    target: &ProxySiteTarget,
) -> SiteProbeItem {
    if !running {
        return failed_target(target, None, "Proxy core is not running");
    }
    let Some(client) = client else {
        return failed_target(target, None, "HTTP client init failed");
    };
    execute_http_probe(client, target).await
}

async fn execute_http_probe(client: &Client, target: &ProxySiteTarget) -> SiteProbeItem {
    let start = Instant::now();
    let Ok(mut current_url) = Url::parse(target.url) else {
        return failed_target(target, None, "Invalid probe URL");
    };
    let deadline = tokio::time::Instant::now() + PROBE_TIMEOUT;

    for hop in 0..=MAX_PROBE_REDIRECTS {
        let Some(remaining) = deadline.checked_duration_since(tokio::time::Instant::now()) else {
            return failed_target(target, Some(elapsed_ms(start)), "Request timed out");
        };
        match tokio::time::timeout(remaining, client.get(current_url.clone()).send()).await {
            Ok(Ok(resp)) => {
                let code = resp.status().as_u16();
                if target.follow_redirects
                    && resp.status().is_redirection()
                    && hop < MAX_PROBE_REDIRECTS
                    && let Some(next_url) = resolve_http_redirect(&current_url, resp.headers())
                {
                    current_url = next_url;
                    continue;
                }
                let (status, detail) = (target.classify)(code);
                return SiteProbeItem {
                    id: target.id.to_owned(),
                    name: target.name.to_owned(),
                    category: target.category,
                    status,
                    latency_ms: Some(elapsed_ms(start)),
                    http_status: Some(code),
                    detail: detail.map(str::to_owned),
                };
            }
            Ok(Err(err)) => {
                return failed_target(target, Some(elapsed_ms(start)), &describe_probe_error(err));
            }
            Err(_) => {
                return failed_target(target, Some(elapsed_ms(start)), "Request timed out");
            }
        }
    }
    failed_target(target, Some(elapsed_ms(start)), "Too many redirects")
}

fn resolve_http_redirect(base: &Url, headers: &reqwest::header::HeaderMap) -> Option<Url> {
    let raw = headers.get(LOCATION)?.to_str().ok()?.trim();
    if raw.is_empty() {
        return None;
    }
    let mut next = base.join(raw).ok()?;
    if !matches!(next.scheme(), "http" | "https") || !next.has_host() {
        return None;
    }
    next.set_fragment(None);
    // Guard against characters accepted by `url::Url` (e.g. `|`, `^`, `{`, `}`)
    // that `http::Uri` rejects inside `reqwest` with `Kind::Builder`.
    let sanitized = sanitize_uri_str(next.as_str());
    Url::parse(&sanitized).ok()
}

fn sanitize_uri_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        let valid_uri_byte = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'.'
                    | b'_'
                    | b'~'
                    | b':'
                    | b'/'
                    | b'?'
                    | b'#'
                    | b'['
                    | b']'
                    | b'@'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
                    | b'%'
            );
        if valid_uri_byte {
            out.push(byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn describe_probe_error(err: reqwest::Error) -> String {
    if err.is_timeout() {
        return "Request timed out".to_owned();
    }
    let mut root: &dyn std::error::Error = &err;
    while let Some(src) = root.source() {
        root = src;
    }
    let msg = root.to_string();
    if msg.is_empty() {
        err.without_url().to_string()
    } else {
        msg
    }
}

fn failed_target(target: &ProxySiteTarget, latency_ms: Option<u64>, detail: &str) -> SiteProbeItem {
    failed_site(target.id, target.name, target.category, latency_ms, detail)
}

async fn probe_fcm_site(mixed_port: u16, running: bool) -> SiteProbeItem {
    let fcm_fail =
        |latency_ms, detail| failed_site("fcm", "FCM", SiteProbeCategory::Push, latency_ms, detail);
    if !running {
        return fcm_fail(None, "Proxy core is not running");
    }
    match probe_fcm_over_proxy(mixed_port, FCM_PROBE_TIMEOUT).await {
        Ok(latency_ms) => SiteProbeItem {
            id: "fcm".to_owned(),
            name: "FCM".to_owned(),
            category: SiteProbeCategory::Push,
            status: SiteProbeStatus::Ok,
            latency_ms: Some(latency_ms),
            http_status: None,
            detail: None,
        },
        Err(FcmProbeFailure::Failed { latency_ms, detail }) => fcm_fail(Some(latency_ms), &detail),
        Err(FcmProbeFailure::Timeout { latency_ms }) => {
            fcm_fail(Some(latency_ms), "Connection timed out")
        }
    }
}

fn failed_site(
    id: &str,
    name: &str,
    category: SiteProbeCategory,
    latency_ms: Option<u64>,
    detail: &str,
) -> SiteProbeItem {
    SiteProbeItem {
        id: id.to_owned(),
        name: name.to_owned(),
        category,
        status: SiteProbeStatus::Failed,
        latency_ms,
        http_status: None,
        detail: Some(detail.to_owned()),
    }
}

pub(super) fn elapsed_ms(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
