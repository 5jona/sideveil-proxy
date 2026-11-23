//! Pure command planner for Android 16+ dual-stack (IPv4/IPv6) TUN routing and rollback.

use super::{
    CHAIN_OUT, CHAIN_PRE, FWMARK_MASK_HEX, MIHOMO_BYPASS_MARK_HEX, ROUTE_TABLE, RULE_PRIORITY,
    TUN_DEVICE, TUN_FWMARK_HEX,
};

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

pub const BYPASS_CIDRS_V6: &[&str] = &["::1/128", "fc00::/7", "fe80::/10", "ff00::/8"];
pub const BYPASS_TCP_PORTS: &[&str] = &["22", "853", "2222", "5555"];
pub const BYPASS_IFACES: &[&str] = &["lo", "ovnet0", "vgate0", TUN_DEVICE];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpFamily {
    V4,
    V6,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CmdSpec {
    pub program: String,
    pub args: Vec<String>,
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

pub fn tun_mark_spec() -> String {
    format!("{TUN_FWMARK_HEX}/{FWMARK_MASK_HEX}")
}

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

pub fn build_rule_del_args(family: IpFamily) -> Vec<String> {
    let mark = tun_mark_spec();
    with_family(
        family,
        &[
            "rule",
            "del",
            "fwmark",
            &mark,
            "lookup",
            ROUTE_TABLE,
            "pref",
            RULE_PRIORITY,
        ],
    )
}

pub fn build_route_flush_args(family: IpFamily) -> Vec<String> {
    with_family(family, &["route", "flush", "table", ROUTE_TABLE])
}

pub fn build_apply_plan(family: IpFamily, device: &str, ipt_bin: &str) -> Vec<CmdSpec> {
    let tun_mark = tun_mark_spec();
    let bypass_mark = bypass_mark_spec();
    let mut cmds = Vec::new();

    if family == IpFamily::V4 {
        cmds.push(CmdSpec::must("ip", &["link", "set", "dev", device, "up"]));
    }
    cmds.push(CmdSpec {
        program: "ip".to_owned(),
        args: with_family(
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
        ),
        allow_failure: false,
    });
    cmds.push(CmdSpec {
        program: "ip".to_owned(),
        args: with_family(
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
        ),
        allow_failure: false,
    });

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

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(cmd: &CmdSpec) -> String {
        format!("{} {}", cmd.program, cmd.args.join(" "))
    }

    #[test]
    fn ipv4_apply_plan_sets_link_policy_and_bypasses() {
        let plan = build_apply_plan(IpFamily::V4, TUN_DEVICE, "/system/bin/iptables-legacy");
        let lines: Vec<String> = plan.iter().map(joined).collect();
        assert_eq!(lines[0], "ip link set dev sideveil-tun0 up");
        assert_eq!(
            lines[2],
            "ip rule add fwmark 0x00400000/0xfff00000 lookup 2024 pref 15000"
        );
        assert!(plan.iter().any(|c| c.allow_failure
            && joined(c) == "/system/bin/iptables-legacy -t mangle -N SIDEVEIL_PROXY_OUT"));
        assert!(lines.iter().any(|l| l
            == "/system/bin/iptables-legacy -t mangle -A SIDEVEIL_PROXY_OUT -m mark --mark 0x00200000/0xfff00000 -j RETURN"));
        assert!(lines.iter().any(|l| l
            == "/system/bin/iptables-legacy -t mangle -A SIDEVEIL_PROXY_OUT -p tcp --sport 2222 -j RETURN"));
        assert!(!lines.iter().any(|l| l
            == "/system/bin/iptables-legacy -t mangle -A SIDEVEIL_PROXY_PRE -p tcp --sport 2222 -j RETURN"));
        assert_eq!(
            lines.last().map(String::as_str),
            Some("/system/bin/iptables-legacy -t mangle -A PREROUTING -j SIDEVEIL_PROXY_PRE")
        );
    }

    #[test]
    fn ipv6_apply_plan_mirrors_policy_and_v6_bypasses() {
        let plan = build_apply_plan(IpFamily::V6, TUN_DEVICE, "/system/bin/ip6tables-legacy");
        let lines: Vec<String> = plan.iter().map(joined).collect();
        assert_eq!(
            lines[0],
            "ip -6 route replace default dev sideveil-tun0 table 2024"
        );
        assert_eq!(
            lines[1],
            "ip -6 rule add fwmark 0x00400000/0xfff00000 lookup 2024 pref 15000"
        );
        for cidr in BYPASS_CIDRS_V6 {
            let expected = format!(
                "/system/bin/ip6tables-legacy -t mangle -A SIDEVEIL_PROXY_OUT -d {cidr} -j RETURN"
            );
            assert!(lines.contains(&expected), "missing {expected}");
        }
        assert!(lines.iter().any(|l| l
            == "/system/bin/ip6tables-legacy -t mangle -A SIDEVEIL_PROXY_PRE -p udp -j MARK --set-xmark 0x00400000/0xfff00000"));
    }

    #[test]
    fn rule_del_matches_exact_fwmark_table_and_priority() {
        assert_eq!(
            build_rule_del_args(IpFamily::V4).join(" "),
            "rule del fwmark 0x00400000/0xfff00000 lookup 2024 pref 15000"
        );
        assert_eq!(
            build_rule_del_args(IpFamily::V6).join(" "),
            "-6 rule del fwmark 0x00400000/0xfff00000 lookup 2024 pref 15000"
        );
        assert_eq!(
            build_route_flush_args(IpFamily::V6).join(" "),
            "-6 route flush table 2024"
        );
    }
}
