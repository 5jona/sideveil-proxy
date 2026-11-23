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
