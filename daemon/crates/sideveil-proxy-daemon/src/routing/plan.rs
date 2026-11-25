//! Pure command planner for Android 16+ dual-stack (IPv4/IPv6) TUN routing,
//! `filter OUTPUT` Private DNS / QUIC / IPv6-leak controls, and rollback.

mod filter;
mod mangle;
#[cfg(test)]
mod tests;

use proxy_core::types::{AppRoutingMode, QuicMode};

pub use self::filter::build_ipv6_reject_plan;
use self::filter::push_filter_chain;
use self::mangle::push_mangle_chain;
use super::{
    CHAIN_FLT, CHAIN_OUT, CHAIN_PRE, FWMARK_MASK_HEX, LEGACY_FWMARK_MASK_HEX,
    LEGACY_OIF_ROUTE_TABLE, LEGACY_RULE_PRIORITIES, MIHOMO_BYPASS_MARK_HEX, ROUTE_TABLE,
    RULE_PRIORITY, TUN_DEVICE, TUN_FWMARK_HEX,
};

/// IPv4 Fake-IP CIDR pool routed explicitly into TUN before LAN/special bypasses.
pub const FAKE_IP_CIDR_V4: &str = "198.18.0.0/16";
/// IPv6 Fake-IP CIDR pool routed explicitly into TUN before ULA `fc00::/7` bypass.
pub const FAKE_IP_CIDR_V6: &str = "fc00::/18";

/// IPv4 destination CIDRs that must always bypass TUN policy routing.
pub const BYPASS_CIDRS_V4: &[&str] = &[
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

/// IPv6 destination CIDRs (loopback, ULA, link-local, multicast) bypassing TUN routing.
pub const BYPASS_CIDRS_V6: &[&str] = &["::1/128", "fc00::/7", "fe80::/10", "ff00::/8"];
/// Management TCP ports bypassing TUN capture (`SSH`, `Strata`, `ADB`).
/// Port `853` (Android Private DNS) is intentionally excluded and actively rejected in `filter OUTPUT`.
pub const BYPASS_TCP_PORTS: &[&str] = &["22", "2222", "5555"];
/// Network interfaces excluded from TUN packet marking.
/// Note: `tun+` matches external VPN interfaces (`tun0`, `tun1`, ...) without matching `sideveil-tun0`.
pub const BYPASS_IFACES: &[&str] = &[
    "lo",
    "ovnet0",
    "vgate0",
    "tun+",
    "wg+",
    "tailscale+",
    TUN_DEVICE,
];
/// Interfaces exempted from `filter OUTPUT` rejection rules.
pub const FILTER_EXEMPT_IFACES: &[&str] = &["lo", "ovnet0", "vgate0", "tun+", "wg+", "tailscale+"];

/// Target IP address family for `ip` and `iptables`/`ip6tables` command synthesis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpFamily {
    /// IPv4 policy routing and `iptables` rules.
    V4,
    /// IPv6 policy routing (`ip -6`) and `ip6tables` rules.
    V6,
}

/// Active routing policy parameters for [`build_apply_plan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingPlanOptions {
    /// Outbound QUIC (`udp/443`) handling policy (`Reject` by default).
    pub quic_mode: QuicMode,
    /// Per-application split-tunneling enforcement mode (`Off`, `Bypass`, `Allowlist`).
    pub app_routing_mode: AppRoutingMode,
    /// Expanded Android UIDs matching configured split-tunneling packages.
    pub app_uids: Vec<u32>,
}

impl Default for RoutingPlanOptions {
    fn default() -> Self {
        Self {
            quic_mode: QuicMode::Reject,
            app_routing_mode: AppRoutingMode::Off,
            app_uids: Vec::new(),
        }
    }
}

/// Planned external command specification executed during TUN setup or teardown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CmdSpec {
    /// Executable name or absolute binary path.
    pub program: String,
    /// Ordered command-line arguments.
    pub args: Vec<String>,
    /// Whether non-zero exit codes are ignored (e.g. `iptables -N` when chain exists).
    pub allow_failure: bool,
}

impl CmdSpec {
    fn must(program: &str, args: &[&str]) -> Self {
        Self {
            program: program.to_owned(),
            args: args.iter().map(|s| (*s).to_owned()).collect(),
            allow_failure: false,
        }
    }
}

pub(super) fn ipt_must(ipt_bin: &str, args: &[&str]) -> CmdSpec {
    let mut full = Vec::with_capacity(args.len() + 2);
    full.push("-w".to_owned());
    full.push("5".to_owned());
    full.extend(args.iter().map(|s| (*s).to_owned()));
    CmdSpec {
        program: ipt_bin.to_owned(),
        args: full,
        allow_failure: false,
    }
}

pub(super) fn ipt_best_effort(ipt_bin: &str, args: &[&str]) -> CmdSpec {
    let mut spec = ipt_must(ipt_bin, args);
    spec.allow_failure = true;
    spec
}

/// Formats the `<mark>/<mask>` specification for TUN-routed packets (`0x00400000/0x0ff00000`).
pub fn tun_mark_spec() -> String {
    format!("{TUN_FWMARK_HEX}/{FWMARK_MASK_HEX}")
}

/// Formats the `<mark>/<mask>` specification for Mihomo outbound bypass sockets (`0x00200000/0x0ff00000`).
pub fn bypass_mark_spec() -> String {
    format!("{MIHOMO_BYPASS_MARK_HEX}/{FWMARK_MASK_HEX}")
}

fn with_family(family: IpFamily, tail: &[&str]) -> Vec<String> {
    let mut args = Vec::with_capacity(tail.len() + 1);
    if family == IpFamily::V6 {
        args.push("-6".to_owned());
    }
    args.extend(tail.iter().map(|s| (*s).to_owned()));
    args
}

fn ip_must(family: IpFamily, tail: &[&str]) -> CmdSpec {
    CmdSpec {
        program: "ip".to_owned(),
        args: with_family(family, tail),
        allow_failure: false,
    }
}

/// Builds `ip [-6] rule del` argument vectors matching current (`pref 9000`, `0x0ff00000`),
/// legacy (`pref 15000`, `0xfff00000`), and residual `oif sideveil-tun0 lookup 2022` rules.
pub fn build_all_rule_del_args(family: IpFamily) -> Vec<Vec<String>> {
    let current_mark = tun_mark_spec();
    let legacy_mark = format!("{TUN_FWMARK_HEX}/{LEGACY_FWMARK_MASK_HEX}");
    let mut specs = Vec::with_capacity(LEGACY_RULE_PRIORITIES.len() * 2 + 1);
    for mark in [current_mark, legacy_mark] {
        for pref in LEGACY_RULE_PRIORITIES {
            let tail = [
                "rule",
                "del",
                "fwmark",
                &mark,
                "lookup",
                ROUTE_TABLE,
                "pref",
                pref,
            ];
            specs.push(with_family(family, &tail));
        }
    }
    specs.push(with_family(
        family,
        &[
            "rule",
            "del",
            "oif",
            TUN_DEVICE,
            "lookup",
            LEGACY_OIF_ROUTE_TABLE,
        ],
    ));
    specs
}

/// Builds `ip [-6] route flush table 2024` arguments for `family`.
pub fn build_route_flush_args(family: IpFamily) -> Vec<String> {
    with_family(family, &["route", "flush", "table", ROUTE_TABLE])
}

/// Synthesizes the ordered sequence of `ip` and `iptables`/`ip6tables` commands to activate TUN routing.
pub fn build_apply_plan(
    family: IpFamily,
    device: &str,
    ipt_bin: &str,
    opts: &RoutingPlanOptions,
) -> Vec<CmdSpec> {
    let tun_mark = tun_mark_spec();
    let bypass_mark = bypass_mark_spec();
    let mut cmds = Vec::new();

    if family == IpFamily::V4 {
        cmds.push(CmdSpec::must("ip", &["link", "set", "dev", device, "up"]));
    }
    cmds.push(ip_must(
        family,
        &[
            "route",
            "replace",
            "default",
            "dev",
            device,
            "table",
            ROUTE_TABLE,
        ],
    ));
    cmds.push(ip_must(
        family,
        &[
            "rule",
            "add",
            "fwmark",
            &tun_mark,
            "lookup",
            ROUTE_TABLE,
            "pref",
            RULE_PRIORITY,
        ],
    ));

    let (fake_ip_cidr, cidrs) = match family {
        IpFamily::V4 => (FAKE_IP_CIDR_V4, BYPASS_CIDRS_V4),
        IpFamily::V6 => (FAKE_IP_CIDR_V6, BYPASS_CIDRS_V6),
    };
    push_mangle_chain(
        &mut cmds,
        family,
        ipt_bin,
        CHAIN_OUT,
        true,
        fake_ip_cidr,
        cidrs,
        &bypass_mark,
        &tun_mark,
        opts,
    );
    push_mangle_chain(
        &mut cmds,
        family,
        ipt_bin,
        CHAIN_PRE,
        false,
        fake_ip_cidr,
        cidrs,
        &bypass_mark,
        &tun_mark,
        opts,
    );
    push_filter_chain(&mut cmds, family, ipt_bin, &bypass_mark, opts);

    cmds.push(ipt_must(
        ipt_bin,
        &["-t", "mangle", "-A", "OUTPUT", "-j", CHAIN_OUT],
    ));
    cmds.push(ipt_must(
        ipt_bin,
        &["-t", "mangle", "-A", "PREROUTING", "-j", CHAIN_PRE],
    ));
    cmds.push(ipt_must(
        ipt_bin,
        &["-t", "filter", "-A", "OUTPUT", "-j", CHAIN_FLT],
    ));
    cmds
}
