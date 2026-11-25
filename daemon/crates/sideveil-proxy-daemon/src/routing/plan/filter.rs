//! `filter OUTPUT` chain planning for Private DNS (`tcp/udp 853`), QUIC (`udp/443`),
//! and IPv6 leak-guard (`icmp6-adm-prohibited`).

use proxy_core::types::{AppRoutingMode, QuicMode};

use super::{
    BYPASS_CIDRS_V6, CmdSpec, FILTER_EXEMPT_IFACES, IpFamily, RoutingPlanOptions, bypass_mark_spec,
    ipt_best_effort, ipt_must,
};
use crate::routing::CHAIN_FLT;

/// Builds a `filter OUTPUT` IPv6 leak-guard plan rejecting global IPv6 traffic when
/// `ipv6` is explicitly disabled or IPv6 TUN setup fails, while exempting Mihomo bypass
/// sockets, local interfaces, and loopback/ULA/link-local/multicast ranges.
pub fn build_ipv6_reject_plan(ipt6_bin: &str) -> Vec<CmdSpec> {
    let bypass_mark = bypass_mark_spec();
    let f = |args: &[&str]| ipt_must(ipt6_bin, args);
    let mut cmds = vec![
        ipt_best_effort(ipt6_bin, &["-t", "filter", "-N", CHAIN_FLT]),
        f(&["-t", "filter", "-F", CHAIN_FLT]),
        f(&[
            "-t",
            "filter",
            "-A",
            CHAIN_FLT,
            "-m",
            "mark",
            "--mark",
            &bypass_mark,
            "-j",
            "RETURN",
        ]),
    ];
    for iface in FILTER_EXEMPT_IFACES {
        cmds.push(f(&[
            "-t", "filter", "-A", CHAIN_FLT, "-o", iface, "-j", "RETURN",
        ]));
    }
    push_link_local_dns_reject_rules(&mut cmds, ipt6_bin);
    for cidr in BYPASS_CIDRS_V6 {
        cmds.push(f(&[
            "-t", "filter", "-A", CHAIN_FLT, "-d", cidr, "-j", "RETURN",
        ]));
    }
    cmds.push(f(&[
        "-t",
        "filter",
        "-A",
        CHAIN_FLT,
        "-j",
        "REJECT",
        "--reject-with",
        "icmp6-adm-prohibited",
    ]));
    cmds.push(f(&["-t", "filter", "-A", "OUTPUT", "-j", CHAIN_FLT]));
    cmds
}

pub(super) fn push_filter_chain(
    cmds: &mut Vec<CmdSpec>,
    family: IpFamily,
    ipt_bin: &str,
    bypass_mark: &str,
    opts: &RoutingPlanOptions,
) {
    let icmp_port_unreach = match family {
        IpFamily::V4 => "icmp-port-unreachable",
        IpFamily::V6 => "icmp6-port-unreachable",
    };
    let f = |args: &[&str]| ipt_must(ipt_bin, args);

    cmds.push(ipt_best_effort(ipt_bin, &["-t", "filter", "-N", CHAIN_FLT]));
    cmds.push(f(&["-t", "filter", "-F", CHAIN_FLT]));
    cmds.push(f(&[
        "-t",
        "filter",
        "-A",
        CHAIN_FLT,
        "-m",
        "mark",
        "--mark",
        bypass_mark,
        "-j",
        "RETURN",
    ]));
    for iface in FILTER_EXEMPT_IFACES {
        cmds.push(f(&[
            "-t", "filter", "-A", CHAIN_FLT, "-o", iface, "-j", "RETURN",
        ]));
    }

    // Reject Android Private DNS (DoT tcp/853 & DoQ udp/853) so opportunistic Private DNS
    // falls back to hijacked port 53 in <1 ms while Mihomo's marked sockets pass freely.
    cmds.push(f(&[
        "-t",
        "filter",
        "-A",
        CHAIN_FLT,
        "-p",
        "tcp",
        "--dport",
        "853",
        "-j",
        "REJECT",
        "--reject-with",
        "tcp-reset",
    ]));
    cmds.push(f(&[
        "-t",
        "filter",
        "-A",
        CHAIN_FLT,
        "-p",
        "udp",
        "--dport",
        "853",
        "-j",
        "REJECT",
        "--reject-with",
        icmp_port_unreach,
    ]));

    if family == IpFamily::V6 {
        push_link_local_dns_reject_rules(cmds, ipt_bin);
    }

    if opts.quic_mode == QuicMode::Reject {
        push_quic_reject_rules(cmds, ipt_bin, icmp_port_unreach, opts);
    }
}

fn push_link_local_dns_reject_rules(cmds: &mut Vec<CmdSpec>, ipt6_bin: &str) {
    let f = |args: &[&str]| ipt_must(ipt6_bin, args);
    // Fast-reject link-local IPv6 DNS (e.g. router fe80::1:53) so Android `netd` immediately falls
    // back to an IPv4/ULA/global resolver that is hijacked into TUN without leaking DNS.
    cmds.push(f(&[
        "-t",
        "filter",
        "-A",
        CHAIN_FLT,
        "-d",
        "fe80::/10",
        "-p",
        "udp",
        "--dport",
        "53",
        "-j",
        "REJECT",
        "--reject-with",
        "icmp6-port-unreachable",
    ]));
    cmds.push(f(&[
        "-t",
        "filter",
        "-A",
        CHAIN_FLT,
        "-d",
        "fe80::/10",
        "-p",
        "tcp",
        "--dport",
        "53",
        "-j",
        "REJECT",
        "--reject-with",
        "tcp-reset",
    ]));
}

fn push_quic_reject_rules(
    cmds: &mut Vec<CmdSpec>,
    ipt_bin: &str,
    icmp_port_unreach: &str,
    opts: &RoutingPlanOptions,
) {
    let f = |args: &[&str]| ipt_must(ipt_bin, args);
    match opts.app_routing_mode {
        AppRoutingMode::Off => {
            cmds.push(f(&[
                "-t",
                "filter",
                "-A",
                CHAIN_FLT,
                "-p",
                "udp",
                "--dport",
                "443",
                "-j",
                "REJECT",
                "--reject-with",
                icmp_port_unreach,
            ]));
        }
        AppRoutingMode::Bypass => {
            for uid in &opts.app_uids {
                let uid_str = uid.to_string();
                cmds.push(f(&[
                    "-t",
                    "filter",
                    "-A",
                    CHAIN_FLT,
                    "-m",
                    "owner",
                    "--uid-owner",
                    &uid_str,
                    "-j",
                    "RETURN",
                ]));
            }
            cmds.push(f(&[
                "-t",
                "filter",
                "-A",
                CHAIN_FLT,
                "-p",
                "udp",
                "--dport",
                "443",
                "-j",
                "REJECT",
                "--reject-with",
                icmp_port_unreach,
            ]));
        }
        AppRoutingMode::Allowlist => {
            for uid in &opts.app_uids {
                let uid_str = uid.to_string();
                cmds.push(f(&[
                    "-t",
                    "filter",
                    "-A",
                    CHAIN_FLT,
                    "-m",
                    "owner",
                    "--uid-owner",
                    &uid_str,
                    "-p",
                    "udp",
                    "--dport",
                    "443",
                    "-j",
                    "REJECT",
                    "--reject-with",
                    icmp_port_unreach,
                ]));
            }
        }
    }
}
