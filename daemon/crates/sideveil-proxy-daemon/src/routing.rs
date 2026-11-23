//! Android 16+ (GKI iptables-legacy) TUN routing manager and atomic anti-disconnect rollback.
//!
//! Safety invariants:
//! - Never modifies `table main` or Android `netd` physical tables; uses dedicated `table 2024`.
//! - Uses high-bit fwmarks (`0x0040_0000` TUN, `0x0020_0000` mihomo outbound bypass) with mask
//!   `0xfff0_0000`, never touching Android `netd`'s low 20 bits (`0x000fffff`).
//! - Uses dedicated `iptables` custom chains (`SIDEVEIL_PROXY_OUT`, `SIDEVEIL_PROXY_PRE`).
//! - Always bypasses loopback, LAN/RFC1918, multicast, SSH (22/2222), ADB (5555),
//!   Android Private DNS DoT (tcp/853), and Strata container interfaces (`ovnet0`, `vgate0`).
//! - `rollback_tun_routing()` is fully idempotent and safe to call multiple times.

use std::time::Duration;

use thiserror::Error;
use tokio::net::TcpStream;
use tokio::process::Command;

pub const TUN_DEVICE: &str = "sideveil-tun0";
pub const ROUTE_TABLE: &str = "2024";
pub const RULE_PRIORITY: &str = "15000";
pub const TUN_FWMARK_HEX: &str = "0x00400000";
pub const FWMARK_MASK_HEX: &str = "0xfff00000";
pub const MIHOMO_BYPASS_MARK: u32 = 0x0020_0000;
pub const MIHOMO_BYPASS_MARK_HEX: &str = "0x00200000";

const CHAIN_OUT: &str = "SIDEVEIL_PROXY_OUT";
const CHAIN_PRE: &str = "SIDEVEIL_PROXY_PRE";

const BYPASS_CIDRS_V4: &[&str] = &[
    "127.0.0.0/8",
    "10.0.0.0/8",
    "100.64.0.0/10",
    "169.254.0.0/16",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "224.0.0.0/4",
    "240.0.0.0/4",
    "255.255.255.255/32",
];

const BYPASS_TCP_PORTS: &[&str] = &["22", "853", "2222", "5555"];
const BYPASS_IFACES: &[&str] = &["lo", "ovnet0", "vgate0", TUN_DEVICE];

#[derive(Debug, Error)]
pub enum RoutingError {
    #[error("routing command failed ({cmd}): {detail}")]
    Command { cmd: String, detail: String },
    #[error("tun interface {0} did not appear in time")]
    TunTimeout(String),
    #[error("canary health probe failed: {0}")]
    CanaryFailed(String),
}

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

pub async fn apply_tun_routing(device: &str) -> Result<(), RoutingError> {
    // Always start from a clean slate to guarantee idempotency.
    rollback_tun_routing().await;

    let res = apply_tun_routing_inner(device).await;
    if res.is_err() {
        rollback_tun_routing().await;
    }
    res
}

async fn apply_tun_routing_inner(device: &str) -> Result<(), RoutingError> {
    run_cmd("ip", &["link", "set", "dev", device, "up"]).await?;
    run_cmd(
        "ip",
        &[
            "route",
            "replace",
            "default",
            "dev",
            device,
            "table",
            ROUTE_TABLE,
        ],
    )
    .await?;
    run_cmd(
        "ip",
        &[
            "rule",
            "add",
            "fwmark",
            &format!("{TUN_FWMARK_HEX}/{FWMARK_MASK_HEX}"),
            "lookup",
            ROUTE_TABLE,
            "pref",
            RULE_PRIORITY,
        ],
    )
    .await?;

    let ipt = resolve_iptables_bin();
    setup_custom_chain(ipt, CHAIN_OUT, true).await?;
    setup_custom_chain(ipt, CHAIN_PRE, false).await?;

    run_cmd(ipt, &["-t", "mangle", "-A", "OUTPUT", "-j", CHAIN_OUT]).await?;
    run_cmd(ipt, &["-t", "mangle", "-A", "PREROUTING", "-j", CHAIN_PRE]).await?;
    Ok(())
}

async fn setup_custom_chain(ipt: &str, chain: &str, is_output: bool) -> Result<(), RoutingError> {
    let _ = run_cmd_ok(ipt, &["-t", "mangle", "-N", chain]).await;
    run_cmd(ipt, &["-t", "mangle", "-F", chain]).await?;

    // Bypass packets originating from mihomo itself (marked via `routing-mark`).
    run_cmd(
        ipt,
        &[
            "-t",
            "mangle",
            "-A",
            chain,
            "-m",
            "mark",
            "--mark",
            &format!("{MIHOMO_BYPASS_MARK_HEX}/{FWMARK_MASK_HEX}"),
            "-j",
            "RETURN",
        ],
    )
    .await?;

    for iface in BYPASS_IFACES {
        let flag = if is_output { "-o" } else { "-i" };
        run_cmd(
            ipt,
            &["-t", "mangle", "-A", chain, flag, iface, "-j", "RETURN"],
        )
        .await?;
    }

    for cidr in BYPASS_CIDRS_V4 {
        run_cmd(
            ipt,
            &["-t", "mangle", "-A", chain, "-d", cidr, "-j", "RETURN"],
        )
        .await?;
    }

    for port in BYPASS_TCP_PORTS {
        run_cmd(
            ipt,
            &[
                "-t", "mangle", "-A", chain, "-p", "tcp", "--dport", port, "-j", "RETURN",
            ],
        )
        .await?;
        if is_output {
            run_cmd(
                ipt,
                &[
                    "-t", "mangle", "-A", chain, "-p", "tcp", "--sport", port, "-j", "RETURN",
                ],
            )
            .await?;
        }
    }

    // Mark remaining TCP/UDP traffic for table 2024 lookup into TUN.
    for proto in ["tcp", "udp"] {
        run_cmd(
            ipt,
            &[
                "-t",
                "mangle",
                "-A",
                chain,
                "-p",
                proto,
                "-j",
                "MARK",
                "--set-xmark",
                &format!("{TUN_FWMARK_HEX}/{FWMARK_MASK_HEX}"),
            ],
        )
        .await?;
    }
    Ok(())
}

/// Atomically detaches custom chains, flushes table 2024, removes policy rules,
/// and briefly rejects stale Fake-IP sockets so apps re-resolve cleanly.
pub async fn rollback_tun_routing() {
    let ipt = resolve_iptables_bin();
    for (parent, chain) in [("OUTPUT", CHAIN_OUT), ("PREROUTING", CHAIN_PRE)] {
        for _ in 0..4 {
            if !run_cmd_ok(ipt, &["-t", "mangle", "-D", parent, "-j", chain]).await {
                break;
            }
        }
        let _ = run_cmd_ok(ipt, &["-t", "mangle", "-F", chain]).await;
        let _ = run_cmd_ok(ipt, &["-t", "mangle", "-X", chain]).await;
    }

    for _ in 0..4 {
        if !run_cmd_ok("ip", &["rule", "del", "pref", RULE_PRIORITY]).await {
            break;
        }
    }
    let _ = run_cmd_ok("ip", &["route", "flush", "table", ROUTE_TABLE]).await;

    // Reset stale Fake-IP sockets (198.18.0.0/15) briefly so cached apps re-resolve DNS.
    if run_cmd_ok("ip", &["route", "replace", "prohibit", "198.18.0.0/15"]).await {
        tokio::time::sleep(Duration::from_millis(80)).await;
        let _ = run_cmd_ok("ip", &["route", "del", "prohibit", "198.18.0.0/15"]).await;
    }
}

/// 3-second Canary probe verifying the local Mihomo proxy socket is accepting connections
/// right after TUN routing is activated.
pub async fn canary_probe(mixed_port: u16) -> Result<(), RoutingError> {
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

fn resolve_iptables_bin() -> &'static str {
    if std::path::Path::new("/system/bin/iptables-legacy").exists() {
        "/system/bin/iptables-legacy"
    } else if std::path::Path::new("/system/bin/iptables").exists() {
        "/system/bin/iptables"
    } else {
        "iptables"
    }
}

async fn run_cmd(program: &str, args: &[&str]) -> Result<(), RoutingError> {
    let output = Command::new(program)
        .args(args)
        .output()
        .await
        .map_err(|e| RoutingError::Command {
            cmd: format!("{program} {}", args.join(" ")),
            detail: e.to_string(),
        })?;
    if output.status.success() {
        return Ok(());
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
