//! Non-blocking Android routing, DNS, GeoData, Google 204, and FCM 5228 connectivity diagnostics.

mod probes;
#[cfg(test)]
mod probes_tests;
mod sanitize;

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use proxy_core::rpc::{DiagnosticCheckItem, DiagnosticStatus, DiagnosticsResponse};
use proxy_core::types::{DnsEnhancedMode, RoutingMode};
use tokio::process::Command;

use self::probes::{probe_dns_hijack, probe_fcm_5228, probe_google_204};
use self::sanitize::sanitize_core_log_tail;
use crate::routing::{ROUTE_TABLE, RULE_PRIORITY, TUN_DEVICE, has_policy_rule, is_link_flags_up};

const CMD_TIMEOUT: Duration = Duration::from_secs(2);

/// Context snapshot passed into [`run_diagnostics`] describing live core and DNS state.
#[derive(Debug, Clone)]
pub struct DiagnosticsContext {
    /// Local mixed HTTP/SOCKS5 proxy port.
    pub mixed_port: u16,
    /// Whether the Mihomo child process is currently running.
    pub running: bool,
    /// Active Android traffic capture mode (`tun` or `local`).
    pub routing_mode: RoutingMode,
    /// Whether IPv6 TUN routing is enabled.
    pub ipv6_enabled: bool,
    /// Effective Mihomo DNS enhanced mode after accounting for split-tunnel overrides.
    pub effective_dns_mode: DnsEnhancedMode,
    /// Raw recent `stderr` lines captured from the running Mihomo core, if any.
    pub raw_core_logs: Vec<String>,
}

/// Runs all 6 diagnostic checks concurrently and returns a structured checklist
/// alongside a redacted recent core log tail when available.
pub async fn run_diagnostics(data_dir: &Path, ctx: DiagnosticsContext) -> DiagnosticsResponse {
    let runtime_dir = data_dir.join("runtime");
    let (private_dns, routing_rule, geodata, dns_hijack, google_204, fcm_5228) = tokio::join!(
        probe_private_dns(),
        probe_routing_rule(ctx.running, ctx.routing_mode, ctx.ipv6_enabled),
        probe_geodata(&runtime_dir),
        probe_dns_hijack(ctx.running, ctx.routing_mode, ctx.effective_dns_mode),
        probe_google_204(ctx.mixed_port, ctx.running),
        probe_fcm_5228(ctx.mixed_port, ctx.running),
    );
    let core_log_tail = if ctx.running {
        sanitize_core_log_tail(&ctx.raw_core_logs)
    } else {
        None
    };
    DiagnosticsResponse {
        checked_at_ms: now_ms(),
        items: vec![
            private_dns,
            routing_rule,
            geodata,
            dns_hijack,
            google_204,
            fcm_5228,
        ],
        core_log_tail,
    }
}

async fn probe_private_dns() -> DiagnosticCheckItem {
    let mode = run_cmd_trimmed("settings", &["get", "global", "private_dns_mode"]).await;
    let spec = run_cmd_trimmed("settings", &["get", "global", "private_dns_specifier"]).await;

    let Some(mode_val) = mode else {
        return DiagnosticCheckItem {
            id: "private_dns".to_owned(),
            status: DiagnosticStatus::Warn,
            summary: "Unable to query Android Private DNS settings".to_owned(),
            detail: Some("settings command unavailable in current environment".to_owned()),
            latency_ms: None,
        };
    };

    let normalized = mode_val.to_ascii_lowercase();
    let spec_clean = spec.filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null"));
    match normalized.as_str() {
        "hostname" => DiagnosticCheckItem {
            id: "private_dns".to_owned(),
            status: DiagnosticStatus::Warn,
            summary: "Strict Private DNS (hostname) is enabled".to_owned(),
            detail: Some(format!(
                "specifier={}; strict DoT may bypass Fake-IP or fail when tcp/853 is blocked",
                spec_clean.as_deref().unwrap_or("<unset>")
            )),
            latency_ms: None,
        },
        "off" | "null" | "" => DiagnosticCheckItem {
            id: "private_dns".to_owned(),
            status: DiagnosticStatus::Ok,
            summary: "Private DNS is off".to_owned(),
            detail: None,
            latency_ms: None,
        },
        "opportunistic" => DiagnosticCheckItem {
            id: "private_dns".to_owned(),
            status: DiagnosticStatus::Ok,
            summary: "Private DNS is opportunistic (cleanly downgraded to port 53)".to_owned(),
            detail: spec_clean.map(|s| format!("specifier={s}")),
            latency_ms: None,
        },
        other => DiagnosticCheckItem {
            id: "private_dns".to_owned(),
            status: DiagnosticStatus::Warn,
            summary: format!("Private DNS mode: {other}"),
            detail: spec_clean.map(|s| format!("specifier={s}")),
            latency_ms: None,
        },
    }
}

async fn probe_routing_rule(
    running: bool,
    routing_mode: RoutingMode,
    ipv6_enabled: bool,
) -> DiagnosticCheckItem {
    if !running {
        return DiagnosticCheckItem {
            id: "routing_rule".to_owned(),
            status: DiagnosticStatus::Warn,
            summary: "Proxy core is stopped".to_owned(),
            detail: Some("Start proxy core to activate TUN policy routing".to_owned()),
            latency_ms: None,
        };
    }
    if routing_mode != RoutingMode::Tun {
        return DiagnosticCheckItem {
            id: "routing_rule".to_owned(),
            status: DiagnosticStatus::Ok,
            summary: "Local proxy mode active (no TUN rules required)".to_owned(),
            detail: None,
            latency_ms: None,
        };
    }

    let (link_out, addr_out, v4_rules, v6_rules) = tokio::join!(
        run_cmd_trimmed("ip", &["link", "show", "dev", TUN_DEVICE]),
        run_cmd_trimmed("ip", &["-6", "addr", "show", "dev", TUN_DEVICE]),
        run_cmd_trimmed("ip", &["rule", "show"]),
        run_cmd_trimmed("ip", &["-6", "rule", "show"]),
    );

    let tun_up = link_out.as_deref().is_some_and(is_link_flags_up);
    let has_v4 = v4_rules
        .as_deref()
        .is_some_and(|out| has_policy_rule(out, RULE_PRIORITY, ROUTE_TABLE));
    let has_v6 = v6_rules
        .as_deref()
        .is_some_and(|out| has_policy_rule(out, RULE_PRIORITY, ROUTE_TABLE));
    let has_inet6 = addr_out.as_deref().is_some_and(|out| out.contains("inet6"));

    let detail = format!(
        "tun_up={tun_up}, v4_pref{RULE_PRIORITY}={has_v4}, v6_pref{RULE_PRIORITY}={has_v6}, tun_inet6={has_inet6}, ipv6_cfg={ipv6_enabled}"
    );
    if !tun_up || !has_v4 {
        DiagnosticCheckItem {
            id: "routing_rule".to_owned(),
            status: DiagnosticStatus::Fail,
            summary: format!("TUN interface or IPv4 pref {RULE_PRIORITY} rule missing"),
            detail: Some(detail),
            latency_ms: None,
        }
    } else if ipv6_enabled && (!has_v6 || !has_inet6) {
        DiagnosticCheckItem {
            id: "routing_rule".to_owned(),
            status: DiagnosticStatus::Warn,
            summary: "IPv4 TUN active; IPv6 TUN or policy rule incomplete".to_owned(),
            detail: Some(detail),
            latency_ms: None,
        }
    } else {
        DiagnosticCheckItem {
            id: "routing_rule".to_owned(),
            status: DiagnosticStatus::Ok,
            summary: format!("TUN {TUN_DEVICE} UP with pref {RULE_PRIORITY} policy rules"),
            detail: Some(detail),
            latency_ms: None,
        }
    }
}

async fn probe_geodata(runtime_dir: &Path) -> DiagnosticCheckItem {
    let dir = runtime_dir.to_path_buf();
    let (geoip_size, geosite_size) = tokio::task::spawn_blocking(move || {
        let geoip =
            file_size(&dir.join("country.mmdb")).or_else(|| file_size(&dir.join("geoip.metadb")));
        let geosite = file_size(&dir.join("geosite.dat"));
        (geoip, geosite)
    })
    .await
    .unwrap_or((None, None));

    match (geoip_size, geosite_size) {
        (Some(ip_sz), Some(site_sz)) => DiagnosticCheckItem {
            id: "geodata".to_owned(),
            status: DiagnosticStatus::Ok,
            summary: "GeoIP and GeoSite databases present".to_owned(),
            detail: Some(format!(
                "country.mmdb={} KiB, geosite.dat={} KiB",
                ip_sz / 1024,
                site_sz / 1024
            )),
            latency_ms: None,
        },
        (Some(_), None) | (None, Some(_)) => DiagnosticCheckItem {
            id: "geodata".to_owned(),
            status: DiagnosticStatus::Warn,
            summary: "GeoData partially missing".to_owned(),
            detail: Some(format!(
                "country.mmdb={}, geosite.dat={}",
                geoip_size.is_some(),
                geosite_size.is_some()
            )),
            latency_ms: None,
        },
        (None, None) => DiagnosticCheckItem {
            id: "geodata".to_owned(),
            status: DiagnosticStatus::Fail,
            summary: "GeoIP/GeoSite databases missing in runtime directory".to_owned(),
            detail: Some(format!("expected under {}", runtime_dir.display())),
            latency_ms: None,
        },
    }
}

fn file_size(path: &Path) -> Option<u64> {
    let meta = std::fs::metadata(path).ok()?;
    (meta.is_file() && meta.len() > 0).then_some(meta.len())
}

async fn run_cmd_trimmed(program: &str, args: &[&str]) -> Option<String> {
    let output = tokio::time::timeout(CMD_TIMEOUT, Command::new(program).args(args).output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
