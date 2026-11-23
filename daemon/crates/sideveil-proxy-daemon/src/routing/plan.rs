//! Pure command planner for Android 16+ dual-stack (IPv4/IPv6) TUN routing and rollback.

#[cfg(test)]
mod tests;

use super::{
    CHAIN_OUT, CHAIN_PRE, FWMARK_MASK_HEX, MIHOMO_BYPASS_MARK_HEX, ROUTE_TABLE, RULE_PRIORITY,
    TUN_DEVICE, TUN_FWMARK_HEX,
};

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
/// Management and Android DoT TCP ports bypassing TUN capture (`SSH`, `DoT`, `Strata`, `ADB`).
pub const BYPASS_TCP_PORTS: &[&str] = &["22", "853", "2222", "5555"];
/// Network interfaces excluded from TUN packet marking.
pub const BYPASS_IFACES: &[&str] = &["lo", "ovnet0", "vgate0", TUN_DEVICE];

/// Target IP address family for `ip` and `iptables`/`ip6tables` command synthesis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpFamily {
    /// IPv4 policy routing and `iptables` mangle rules.
    V4,
    /// IPv6 policy routing (`ip -6`) and `ip6tables` mangle rules.
    V6,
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

    fn best_effort(program: &str, args: &[&str]) -> Self {
        Self {
            program: program.to_owned(),
            args: args.iter().map(|s| (*s).to_owned()).collect(),
            allow_failure: true,
        }
    }
}

/// Formats the `<mark>/<mask>` specification for TUN-routed packets (`0x00400000/0xfff00000`).
pub fn tun_mark_spec() -> String {
    format!("{TUN_FWMARK_HEX}/{FWMARK_MASK_HEX}")
}

/// Formats the `<mark>/<mask>` specification for Mihomo outbound bypass sockets (`0x00200000/0xfff00000`).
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

/// Builds `ip [-6] rule del` arguments matching the exact SideVeil fwmark, table, and priority.
pub fn build_rule_del_args(family: IpFamily) -> Vec<String> {
    let mark = tun_mark_spec();
    let tail = [
        "rule",
        "del",
        "fwmark",
        &mark,
        "lookup",
        ROUTE_TABLE,
        "pref",
        RULE_PRIORITY,
    ];
    with_family(family, &tail)
}

/// Builds `ip [-6] route flush table 2024` arguments for `family`.
pub fn build_route_flush_args(family: IpFamily) -> Vec<String> {
    with_family(family, &["route", "flush", "table", ROUTE_TABLE])
}

/// Synthesizes the ordered sequence of `ip` and `iptables`/`ip6tables` commands to activate TUN routing.
pub fn build_apply_plan(family: IpFamily, device: &str, ipt_bin: &str) -> Vec<CmdSpec> {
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

    let cidrs = match family {
        IpFamily::V4 => BYPASS_CIDRS_V4,
        IpFamily::V6 => BYPASS_CIDRS_V6,
    };
    push_chain_plan(
        &mut cmds,
        ipt_bin,
        CHAIN_OUT,
        true,
        cidrs,
        &bypass_mark,
        &tun_mark,
    );
    push_chain_plan(
        &mut cmds,
        ipt_bin,
        CHAIN_PRE,
        false,
        cidrs,
        &bypass_mark,
        &tun_mark,
    );
    cmds.push(CmdSpec::must(
        ipt_bin,
        &["-t", "mangle", "-A", "OUTPUT", "-j", CHAIN_OUT],
    ));
    cmds.push(CmdSpec::must(
        ipt_bin,
        &["-t", "mangle", "-A", "PREROUTING", "-j", CHAIN_PRE],
    ));
    cmds
}

fn push_chain_plan(
    cmds: &mut Vec<CmdSpec>,
    ipt_bin: &str,
    chain: &str,
    is_output: bool,
    cidrs: &[&str],
    bypass_mark: &str,
    tun_mark: &str,
) {
    let m = |args: &[&str]| CmdSpec::must(ipt_bin, args);
    cmds.push(CmdSpec::best_effort(
        ipt_bin,
        &["-t", "mangle", "-N", chain],
    ));
    cmds.push(m(&["-t", "mangle", "-F", chain]));
    cmds.push(m(&[
        "-t",
        "mangle",
        "-A",
        chain,
        "-m",
        "mark",
        "--mark",
        bypass_mark,
        "-j",
        "RETURN",
    ]));
    let iface_flag = if is_output { "-o" } else { "-i" };
    for iface in BYPASS_IFACES {
        cmds.push(m(&[
            "-t", "mangle", "-A", chain, iface_flag, iface, "-j", "RETURN",
        ]));
    }
    for cidr in cidrs {
        cmds.push(m(&[
            "-t", "mangle", "-A", chain, "-d", cidr, "-j", "RETURN",
        ]));
    }
    for port in BYPASS_TCP_PORTS {
        cmds.push(m(&[
            "-t", "mangle", "-A", chain, "-p", "tcp", "--dport", port, "-j", "RETURN",
        ]));
        if is_output {
            cmds.push(m(&[
                "-t", "mangle", "-A", chain, "-p", "tcp", "--sport", port, "-j", "RETURN",
            ]));
        }
    }
    for proto in ["tcp", "udp"] {
        cmds.push(m(&[
            "-t",
            "mangle",
            "-A",
            chain,
            "-p",
            proto,
            "-j",
            "MARK",
            "--set-xmark",
            tun_mark,
        ]));
    }
}
