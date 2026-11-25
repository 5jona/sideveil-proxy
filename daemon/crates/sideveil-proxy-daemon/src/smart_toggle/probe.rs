//! Linux `/proc/net/route` default gateway parsing and OpenClash `/version` HTTP probing.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use proxy_core::types::SmartToggleConfig;
use reqwest::Client;
use serde_json::Value;
use sideveil_protocol::sensor::NetworkContextSnapshot;

const OPENCLASH_PROBE_TIMEOUT: Duration = Duration::from_millis(1200);
const RTF_UP: u32 = 0x1;
const RTF_GATEWAY: u32 = 0x2;

/// Parses Linux `/proc/net/route` content and extracts the first non-TUN default IPv4 gateway.
pub(crate) fn parse_default_ipv4_gateway(proc_net_route: &str) -> Option<Ipv4Addr> {
    for line in proc_net_route.lines().skip(1) {
        let mut cols = line.split_whitespace();
        let (Some(iface), Some(dest), Some(gw_hex), Some(flags_hex)) =
            (cols.next(), cols.next(), cols.next(), cols.next())
        else {
            continue;
        };
        if iface.starts_with("sideveil-tun") || iface.starts_with("tun") || dest != "00000000" {
            continue;
        }
        let (Ok(flags), Ok(raw)) = (
            u32::from_str_radix(flags_hex, 16),
            u32::from_str_radix(gw_hex, 16),
        ) else {
            continue;
        };
        if (flags & (RTF_UP | RTF_GATEWAY)) != (RTF_UP | RTF_GATEWAY) {
            continue;
        }
        let [a, b, c, d] = raw.to_le_bytes();
        let addr = Ipv4Addr::new(a, b, c, d);
        if !addr.is_unspecified() && !addr.is_loopback() {
            return Some(addr);
        }
    }
    None
}

/// Reads the host default IPv4 gateway from `/proc/net/route` on a blocking worker thread.
pub(crate) async fn read_default_ipv4_gateway() -> Option<Ipv4Addr> {
    tokio::task::spawn_blocking(|| {
        std::fs::read_to_string("/proc/net/route")
            .ok()
            .and_then(|raw| parse_default_ipv4_gateway(&raw))
    })
    .await
    .ok()
    .flatten()
}

/// Returns `true` when an HTTP `/version` JSON payload matches a Clash / Mihomo / Meta signature.
pub(crate) fn is_clash_version_json(body: &str) -> bool {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    let Some(version) = map.get("version").and_then(Value::as_str) else {
        return false;
    };
    if map.get("meta").and_then(Value::as_bool) == Some(true)
        || map.get("premium").and_then(Value::as_bool) == Some(true)
    {
        return true;
    }
    let lower = version.to_ascii_lowercase();
    lower.contains("clash") || lower.contains("mihomo") || lower.contains("meta")
}

/// Probes `http://<gateway>:<port>/version` with a strict `1200ms` timeout for an OpenClash API.
pub(crate) async fn probe_openclash_gateway(gateway: IpAddr, port: u16) -> bool {
    if port == 0 {
        return false;
    }
    let Ok(client) = Client::builder()
        .no_proxy()
        .timeout(OPENCLASH_PROBE_TIMEOUT)
        .build()
    else {
        return false;
    };
    let url = match gateway {
        IpAddr::V4(v4) => format!("http://{v4}:{port}/version"),
        IpAddr::V6(v6) => format!("http://[{v6}]:{port}/version"),
    };
    match client.get(&url).send().await {
        Ok(resp) if resp.status().is_success() => {
            resp.text().await.is_ok_and(|b| is_clash_version_json(&b))
        }
        _ => false,
    }
}

pub(super) async fn try_probe_openclash(
    cfg: &SmartToggleConfig,
    net_ctx: Option<&NetworkContextSnapshot>,
) -> Option<String> {
    if !cfg.probe_openclash {
        return None;
    }
    let gw = resolve_probe_gateway(net_ctx).await?;
    if probe_openclash_gateway(gw, cfg.openclash_port).await {
        return Some(format!(
            "OpenClash detected on gateway port {}",
            cfg.openclash_port
        ));
    }
    None
}

async fn resolve_probe_gateway(net_ctx: Option<&NetworkContextSnapshot>) -> Option<IpAddr> {
    if let Some(raw) = net_ctx.and_then(|c| c.gateway.as_deref())
        && let Ok(ip) = raw.trim().parse::<IpAddr>()
        && !ip.is_unspecified()
        && !ip.is_loopback()
    {
        return Some(ip);
    }
    read_default_ipv4_gateway().await.map(IpAddr::V4)
}
