//! Android 16+ (GKI iptables-legacy / ip6tables-legacy) dual-stack TUN routing manager
//! and atomic anti-disconnect rollback.
//!
//! Safety invariants:
//! - Never modifies `table main` or Android `netd` physical tables; uses dedicated `table 2024`.
//! - Uses policy priority `9000` ahead of Android `netd` `pref 13000`/`14000` rules so
//!   `Network.bindSocket()` apps (Cronet / GMS / Play Store) route cleanly into `sideveil-tun0`.
//! - Uses high-bit fwmarks (`0x0040_0000` TUN, `0x0020_0000` mihomo outbound bypass) with mask
//!   `0x0ff0_0000`, never touching Android `netd`'s low 20 bits (`0x000fffff`) or ColorOS
//!   `wakeupctrl`'s high bits (`0xf000_0000`, e.g. `0x8000_0000`).
//! - Uses dedicated custom chains (`SIDEVEIL_PROXY_OUT`, `SIDEVEIL_PROXY_PRE`, `SIDEVEIL_PROXY_FLT`)
//!   and passes `-w 5` to every `iptables`/`ip6tables` call to avoid `netd` xtables lock races.
//! - `rollback_tun_routing()` matches exact fwmark + table + priority (9000 & legacy 15000) and
//!   is fully idempotent.

pub mod apps;
mod plan;

use std::path::Path;
use std::time::Duration;

use proxy_core::PLUGIN_ID;
use proxy_core::types::{AppRoutingConfig, QuicMode};
use thiserror::Error;
use tokio::net::TcpStream;
use tokio::process::Command;

use self::apps::resolve_app_uids;
pub use self::plan::RoutingPlanOptions;
use self::plan::{
    CmdSpec, FAKE_IP_CIDR_V6, IpFamily, build_all_rule_del_args, build_apply_plan,
    build_ipv6_reject_plan, build_route_flush_args,
};

/// Android TUN interface name created by Mihomo.
pub const TUN_DEVICE: &str = "sideveil-tun0";
/// Dedicated Linux policy routing table ID isolated from Android `netd`.
pub const ROUTE_TABLE: &str = "2024";
/// Residual Mihomo `auto-route` table ID cleaned up for `oif sideveil-tun0` rules during rollback.
pub const LEGACY_OIF_ROUTE_TABLE: &str = "2022";
/// `ip rule` preference priority beating Android `netd` `pref 13000`/`14000` rules.
pub const RULE_PRIORITY: &str = "9000";
/// Both active (`9000`) and legacy (`15000`) rule priorities cleaned up on teardown.
pub const LEGACY_RULE_PRIORITIES: &[&str] = &["9000", "15000"];
/// High-bit fwmark value tagging packets routed into [`TUN_DEVICE`].
pub const TUN_FWMARK_HEX: &str = "0x00400000";
/// Narrowed fwmark mask preserving Android `netd`'s low 20 bits (`0x000fffff`) and
/// OEM/ColorOS `wakeupctrl` top bits (`0xf0000000`, e.g. `0x80000000`).
pub const FWMARK_MASK_HEX: &str = "0x0ff00000";
/// Legacy fwmark mask retained solely for idempotent rollback across daemon upgrades.
pub const LEGACY_FWMARK_MASK_HEX: &str = "0xfff00000";
/// Outbound socket fwmark applied by Mihomo (and direct recovery fetches) to bypass TUN routing.
pub const MIHOMO_BYPASS_MARK: u32 = 0x0020_0000;
/// Hex string representation of [`MIHOMO_BYPASS_MARK`] for `iptables` matching.
pub const MIHOMO_BYPASS_MARK_HEX: &str = "0x00200000";

const CHAIN_OUT: &str = "SIDEVEIL_PROXY_OUT";
const CHAIN_PRE: &str = "SIDEVEIL_PROXY_PRE";
const CHAIN_FLT: &str = "SIDEVEIL_PROXY_FLT";

/// Effective runtime parameters passed to [`apply_tun_routing`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingApplyConfig {
    /// Whether IPv6 TUN routing is enabled; when `false`, outbound global IPv6 is actively rejected.
    pub ipv6_enabled: bool,
    /// Outbound QUIC (`udp/443`) handling policy.
    pub quic_mode: QuicMode,
    /// Per-application split-tunneling configuration.
    pub app_routing: AppRoutingConfig,
}

/// Errors raised while configuring or probing Android TUN policy routing.
#[derive(Debug, Error)]
pub enum RoutingError {
    /// An `ip`, `iptables`, or `ip6tables` invocation exited with an error.
    #[error("routing command failed ({cmd}): {detail}")]
    Command {
        /// Full command line that failed.
        cmd: String,
        /// Captured `stderr` or exit status description.
        detail: String,
    },
    /// The expected TUN network interface did not appear before the readiness deadline.
    #[error("tun interface {0} did not appear in time")]
    TunTimeout(String),
    /// Post-TUN canary verification failed.
    #[error("canary health probe failed: {0}")]
    CanaryFailed(String),
}

/// Polls `ip link show dev <device>` until the TUN interface is visible or `timeout` elapses.
pub async fn wait_for_tun_interface(device: &str, timeout: Duration) -> Result<(), RoutingError> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if run_cmd_ok("ip", &["link", "show", "dev", device]).await {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(RoutingError::TunTimeout(device.to_owned()));
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}

/// Applies dual-stack TUN routing rules, `mangle` chains, and `filter OUTPUT` controls for `device`,
/// rolling back automatically if any required IPv4 routing command fails.
pub async fn apply_tun_routing(
    device: &str,
    config: &RoutingApplyConfig,
) -> Result<(), RoutingError> {
    rollback_tun_routing().await;

    let res = apply_tun_routing_inner(device, config).await;
    if res.is_err() {
        rollback_tun_routing().await;
    }
    res
}

async fn apply_tun_routing_inner(
    device: &str,
    config: &RoutingApplyConfig,
) -> Result<(), RoutingError> {
    let packages = config.app_routing.packages.clone();
    let app_uids = tokio::task::spawn_blocking(move || resolve_app_uids(&packages))
        .await
        .unwrap_or_default();
    let plan_opts = RoutingPlanOptions {
        quic_mode: config.quic_mode,
        app_routing_mode: config.app_routing.mode,
        app_uids,
    };

    let ipt4 = resolve_iptables_bin();
    execute_plan(&build_apply_plan(IpFamily::V4, device, ipt4, &plan_opts)).await?;

    let ipt6 = resolve_ip6tables_bin();
    if config.ipv6_enabled {
        if let Err(err) =
            execute_plan(&build_apply_plan(IpFamily::V6, device, ipt6, &plan_opts)).await
        {
            eprintln!(
                "[{PLUGIN_ID}] IPv6 TUN routing unavailable; enforcing IPv6 leak rejection while keeping IPv4 TUN active: {err}"
            );
            rollback_family(IpFamily::V6, ipt6).await;
            let _ = execute_plan(&build_ipv6_reject_plan(ipt6)).await;
        }
    } else if let Err(err) = execute_plan(&build_ipv6_reject_plan(ipt6)).await {
        eprintln!("[{PLUGIN_ID}] IPv6 leak-guard filter unavailable: {err}");
    }
    Ok(())
}

async fn execute_plan(plan: &[CmdSpec]) -> Result<(), RoutingError> {
    for step in plan {
        let arg_refs: Vec<&str> = step.args.iter().map(String::as_str).collect();
        if step.allow_failure {
            let _ = run_cmd_ok(&step.program, &arg_refs).await;
        } else {
            run_cmd(&step.program, &arg_refs).await?;
        }
    }
    Ok(())
}

/// Atomically detaches IPv4/IPv6 custom chains, flushes table 2024, removes exact-matched
/// policy rules (`pref 9000` and legacy `pref 15000`), and briefly resets stale Fake-IP sockets.
pub async fn rollback_tun_routing() {
    rollback_family(IpFamily::V4, resolve_iptables_bin()).await;
    rollback_family(IpFamily::V6, resolve_ip6tables_bin()).await;

    // Reset stale Fake-IP sockets briefly so cached apps re-resolve DNS cleanly.
    let v4_prohibit = run_cmd_ok("ip", &["route", "replace", "prohibit", "198.18.0.0/15"]).await;
    let v6_prohibit = run_cmd_ok(
        "ip",
        &["-6", "route", "replace", "prohibit", FAKE_IP_CIDR_V6],
    )
    .await;
    if v4_prohibit || v6_prohibit {
        tokio::time::sleep(Duration::from_millis(80)).await;
        if v4_prohibit {
            let _ = run_cmd_ok("ip", &["route", "del", "prohibit", "198.18.0.0/15"]).await;
        }
        if v6_prohibit {
            let _ = run_cmd_ok("ip", &["-6", "route", "del", "prohibit", FAKE_IP_CIDR_V6]).await;
        }
    }
}

async fn rollback_family(family: IpFamily, ipt: &str) {
    for (table, parent, chain) in [
        ("mangle", "OUTPUT", CHAIN_OUT),
        ("mangle", "PREROUTING", CHAIN_PRE),
        ("filter", "OUTPUT", CHAIN_FLT),
    ] {
        for _ in 0..4 {
            if !run_cmd_ok(ipt, &["-w", "5", "-t", table, "-D", parent, "-j", chain]).await {
                break;
            }
        }
        let _ = run_cmd_ok(ipt, &["-w", "5", "-t", table, "-F", chain]).await;
        let _ = run_cmd_ok(ipt, &["-w", "5", "-t", table, "-X", chain]).await;
    }

    for rule_del in build_all_rule_del_args(family) {
        let rule_del_refs: Vec<&str> = rule_del.iter().map(String::as_str).collect();
        for _ in 0..4 {
            if !run_cmd_ok("ip", &rule_del_refs).await {
                break;
            }
        }
    }

    let route_flush = build_route_flush_args(family);
    let route_flush_refs: Vec<&str> = route_flush.iter().map(String::as_str).collect();
    let _ = run_cmd_ok("ip", &route_flush_refs).await;
}

/// Post-activation Canary verification confirming `sideveil-tun0` is UP, policy rule `pref 9000`
/// is installed in IPv4 policy routing, and Mihomo's local mixed listener accepts connections.
pub async fn canary_probe(device: &str, mixed_port: u16) -> Result<(), RoutingError> {
    let link_out = run_cmd_stdout("ip", &["link", "show", "dev", device]).await?;
    if !is_link_flags_up(&link_out) {
        return Err(RoutingError::CanaryFailed(format!(
            "interface {device} is not UP"
        )));
    }

    let rule_out = run_cmd_stdout("ip", &["rule", "show"]).await?;
    if !has_policy_rule(&rule_out, RULE_PRIORITY, ROUTE_TABLE) {
        return Err(RoutingError::CanaryFailed(format!(
            "missing ip rule pref {RULE_PRIORITY} lookup {ROUTE_TABLE}"
        )));
    }

    let addr = format!("127.0.0.1:{mixed_port}");
    match tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(&addr)).await {
        Ok(Ok(_stream)) => Ok(()),
        Ok(Err(err)) => Err(RoutingError::CanaryFailed(format!(
            "connect {addr} failed: {err}"
        ))),
        Err(_) => Err(RoutingError::CanaryFailed(format!(
            "connect {addr} timed out after 3s"
        ))),
    }
}

/// Returns `true` if `ip link show` output indicates the administrative `UP` flag is active.
pub(crate) fn is_link_flags_up(ip_link_output: &str) -> bool {
    ip_link_output.lines().any(|line| {
        let Some(start) = line.find('<') else {
            return false;
        };
        let Some(end) = line[start + 1..].find('>') else {
            return false;
        };
        line[start + 1..start + 1 + end]
            .split(',')
            .any(|flag| flag == "UP")
    })
}

/// Returns `true` if `ip rule show` output contains a line matching both `priority` and `table`.
pub(crate) fn has_policy_rule(ip_rule_output: &str, priority: &str, table: &str) -> bool {
    let prefix = format!("{priority}:");
    let lookup_tok = format!("lookup {table}");
    ip_rule_output
        .lines()
        .any(|line| line.trim_start().starts_with(&prefix) && line.contains(&lookup_tok))
}

fn resolve_iptables_bin() -> &'static str {
    if Path::new("/system/bin/iptables-legacy").exists() {
        "/system/bin/iptables-legacy"
    } else if Path::new("/system/bin/iptables").exists() {
        "/system/bin/iptables"
    } else {
        "iptables"
    }
}

fn resolve_ip6tables_bin() -> &'static str {
    if Path::new("/system/bin/ip6tables-legacy").exists() {
        "/system/bin/ip6tables-legacy"
    } else if Path::new("/system/bin/ip6tables").exists() {
        "/system/bin/ip6tables"
    } else {
        "ip6tables"
    }
}

async fn run_cmd(program: &str, args: &[&str]) -> Result<(), RoutingError> {
    let _ = run_cmd_stdout(program, args).await?;
    Ok(())
}

async fn run_cmd_stdout(program: &str, args: &[&str]) -> Result<String, RoutingError> {
    let output = Command::new(program)
        .args(args)
        .output()
        .await
        .map_err(|e| RoutingError::Command {
            cmd: format!("{program} {}", args.join(" ")),
            detail: e.to_string(),
        })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(RoutingError::Command {
        cmd: format!("{program} {}", args.join(" ")),
        detail: if stderr.is_empty() {
            format!("exit status {}", output.status)
        } else {
            stderr
        },
    })
}

async fn run_cmd_ok(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .output()
        .await
        .is_ok_and(|out| out.status.success())
}
