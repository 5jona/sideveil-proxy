//! Concurrent direct (SO_MARK bypass) vs. proxy egress IP, geolocation, and ASN lookup.

use std::time::{Duration, Instant};

use proxy_core::rpc::{EgressIpInfo, EgressIpResponse};
use reqwest::{Client, Proxy};
use serde_json::Value;

use super::{elapsed_ms, now_ms};
use crate::fetcher::bypass_relay::BypassRelay;

const EGRESS_TIMEOUT: Duration = Duration::from_secs(5);
const EGRESS_UA: &str = "curl/8.7.1";

const IPSB_URL: &str = "https://api.ip.sb/geoip";
const IPWHOIS_URL: &str = "https://ipwho.is/";
const IPIP_URL: &str = "https://myip.ipip.net/json";
const CF_TRACE_URL: &str = "https://1.1.1.1/cdn-cgi/trace";

#[derive(Debug, Clone, Copy)]
enum EgressProvider {
    IpSb,
    IpWhoIs,
    IpIpNet,
    CloudflareTrace,
}

impl EgressProvider {
    const fn url(self) -> &'static str {
        match self {
            Self::IpSb => IPSB_URL,
            Self::IpWhoIs => IPWHOIS_URL,
            Self::IpIpNet => IPIP_URL,
            Self::CloudflareTrace => CF_TRACE_URL,
        }
    }

    const fn source(self) -> &'static str {
        match self {
            Self::IpSb => "api.ip.sb",
            Self::IpWhoIs => "ipwho.is",
            Self::IpIpNet => "myip.ipip.net",
            Self::CloudflareTrace => "1.1.1.1",
        }
    }
}

/// Checks proxy egress IP (through `mixed_port`) and direct egress IP (through `BypassRelay`
/// `SO_MARK` when TUN is running) concurrently.
pub(crate) async fn check_egress_ip(mixed_port: u16, running: bool) -> EgressIpResponse {
    let (proxy, direct) = tokio::join!(
        probe_proxy_egress(mixed_port, running),
        probe_direct_egress(running),
    );
    EgressIpResponse {
        checked_at_ms: now_ms(),
        proxy,
        direct,
    }
}

async fn probe_proxy_egress(mixed_port: u16, running: bool) -> EgressIpInfo {
    if !running {
        return EgressIpInfo {
            ok: false,
            error: Some("Proxy core is not running".to_owned()),
            ..EgressIpInfo::default()
        };
    }
    let client = match build_egress_client(Some(&format!("http://127.0.0.1:{mixed_port}"))) {
        Ok(c) => c,
        Err(err) => {
            return EgressIpInfo {
                ok: false,
                error: Some(err),
                ..EgressIpInfo::default()
            };
        }
    };
    query_with_fallback(
        &client,
        &[
            EgressProvider::IpSb,
            EgressProvider::IpWhoIs,
            EgressProvider::CloudflareTrace,
        ],
    )
    .await
}

async fn probe_direct_egress(running: bool) -> EgressIpInfo {
    let relay = if running {
        match BypassRelay::start().await {
            Ok(r) => Some(r),
            Err(err) => {
                return EgressIpInfo {
                    ok: false,
                    error: Some(format!("bypass relay failed: {err}")),
                    ..EgressIpInfo::default()
                };
            }
        }
    } else {
        None
    };

    let proxy_url = relay.as_ref().map(BypassRelay::proxy_url);
    let client = match build_egress_client(proxy_url.as_deref()) {
        Ok(c) => c,
        Err(err) => {
            return EgressIpInfo {
                ok: false,
                error: Some(err),
                ..EgressIpInfo::default()
            };
        }
    };
    let info = query_with_fallback(
        &client,
        &[
            EgressProvider::IpIpNet,
            EgressProvider::IpSb,
            EgressProvider::IpWhoIs,
        ],
    )
    .await;
    drop(relay);
    info
}

fn build_egress_client(proxy_url: Option<&str>) -> Result<Client, String> {
    let mut builder = Client::builder()
        .user_agent(EGRESS_UA)
        .timeout(EGRESS_TIMEOUT);
    if let Some(url) = proxy_url {
        let proxy = Proxy::all(url).map_err(|e| format!("proxy setup failed: {e}"))?;
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|e| format!("http client init failed: {e}"))
}

async fn query_with_fallback(client: &Client, providers: &[EgressProvider]) -> EgressIpInfo {
    let mut last_err = "all egress providers failed".to_owned();
    for &provider in providers {
        let start = Instant::now();
        match client.get(provider.url()).send().await {
            Ok(resp) if resp.status().is_success() => match resp.text().await {
                Ok(body) => {
                    let latency = elapsed_ms(start);
                    let parsed = match provider {
                        EgressProvider::IpSb => parse_ipsb_geoip(&body),
                        EgressProvider::IpWhoIs => parse_ipwhois(&body),
                        EgressProvider::IpIpNet => parse_ipip_json(&body),
                        EgressProvider::CloudflareTrace => parse_cf_trace(&body),
                    };
                    if let Some(mut info) = parsed {
                        info.ok = true;
                        info.latency_ms = Some(latency);
                        info.source = Some(provider.source().to_owned());
                        return info;
                    }
                    last_err = format!("{} returned unparseable payload", provider.source());
                }
                Err(err) => {
                    last_err = format!("{} read failed: {}", provider.source(), err.without_url());
                }
            },
            Ok(resp) => {
                last_err = format!("{} HTTP {}", provider.source(), resp.status().as_u16());
            }
            Err(err) => {
                last_err = format!("{}: {}", provider.source(), err.without_url());
            }
        }
    }
    EgressIpInfo {
        ok: false,
        error: Some(last_err),
        ..EgressIpInfo::default()
    }
}

/// Parses `https://api.ip.sb/geoip` JSON payload.
pub(crate) fn parse_ipsb_geoip(body: &str) -> Option<EgressIpInfo> {
    let v: Value = serde_json::from_str(body).ok()?;
    let ip = non_empty_str(v.get("ip"))?;
    let asn = v
        .get("asn")
        .and_then(Value::as_u64)
        .map(|n| format!("AS{n}"));
    Some(EgressIpInfo {
        ok: true,
        ip: Some(ip),
        country: non_empty_str(v.get("country_code")).or_else(|| non_empty_str(v.get("country"))),
        region: non_empty_str(v.get("region")),
        city: non_empty_str(v.get("city")),
        isp: non_empty_str(v.get("isp")).or_else(|| non_empty_str(v.get("organization"))),
        asn,
        latency_ms: None,
        source: None,
        error: None,
    })
}

/// Parses `https://ipwho.is/` JSON payload.
pub(crate) fn parse_ipwhois(body: &str) -> Option<EgressIpInfo> {
    let v: Value = serde_json::from_str(body).ok()?;
    if v.get("success").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let ip = non_empty_str(v.get("ip"))?;
    let conn = v.get("connection");
    let asn = conn
        .and_then(|c| c.get("asn"))
        .and_then(Value::as_u64)
        .map(|n| format!("AS{n}"));
    let isp =
        conn.and_then(|c| non_empty_str(c.get("isp")).or_else(|| non_empty_str(c.get("org"))));
    Some(EgressIpInfo {
        ok: true,
        ip: Some(ip),
        country: non_empty_str(v.get("country_code")).or_else(|| non_empty_str(v.get("country"))),
        region: non_empty_str(v.get("region")),
        city: non_empty_str(v.get("city")),
        isp,
        asn,
        latency_ms: None,
        source: None,
        error: None,
    })
}

/// Parses `https://myip.ipip.net/json` payload (`{ ret: "ok", data: { ip, location: [...] } }`).
pub(crate) fn parse_ipip_json(body: &str) -> Option<EgressIpInfo> {
    let v: Value = serde_json::from_str(body).ok()?;
    let data = v.get("data")?;
    let ip = non_empty_str(data.get("ip"))?;
    let loc = data.get("location").and_then(Value::as_array);
    let item = |idx: usize| -> Option<String> {
        loc.and_then(|arr| arr.get(idx))
            .and_then(|val| non_empty_str(Some(val)))
    };
    Some(EgressIpInfo {
        ok: true,
        ip: Some(ip),
        country: item(0),
        region: item(1),
        city: item(2),
        isp: item(4).or_else(|| item(3)),
        asn: None,
        latency_ms: None,
        source: None,
        error: None,
    })
}

/// Parses Cloudflare `cdn-cgi/trace` key=value text format.
pub(crate) fn parse_cf_trace(body: &str) -> Option<EgressIpInfo> {
    let mut ip = None;
    let mut loc = None;
    for line in body.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let val = v.trim();
            if val.is_empty() {
                continue;
            }
            match k.trim() {
                "ip" => ip = Some(val.to_owned()),
                "loc" => loc = Some(val.to_owned()),
                _ => {}
            }
        }
    }
    Some(EgressIpInfo {
        ok: true,
        ip: Some(ip?),
        country: loc,
        ..EgressIpInfo::default()
    })
}

fn non_empty_str(val: Option<&Value>) -> Option<String> {
    let s = val?.as_str()?.trim();
    (!s.is_empty()).then(|| s.to_owned())
}
