use proxy_core::types::{AppRoutingMode, QuicMode};

use super::*;
use crate::routing::{has_policy_rule, is_link_flags_up};

fn joined(cmd: &CmdSpec) -> String {
    format!("{} {}", cmd.program, cmd.args.join(" "))
}

#[test]
fn ipv4_apply_plan_uses_pref_9000_wait_lock_fake_ip_and_filter_rejects() {
    let plan = build_apply_plan(
        IpFamily::V4,
        TUN_DEVICE,
        "/system/bin/iptables-legacy",
        &RoutingPlanOptions::default(),
    );
    let lines: Vec<String> = plan.iter().map(joined).collect();

    assert_eq!(lines[0], "ip link set dev sideveil-tun0 up");
    assert_eq!(
        lines[2],
        "ip rule add fwmark 0x00400000/0x0ff00000 lookup 2024 pref 9000"
    );

    // Every iptables invocation must include `-w 5` to prevent netd lock contention.
    for cmd in plan.iter().filter(|c| c.program.contains("iptables")) {
        assert_eq!(cmd.args.first().map(String::as_str), Some("-w"));
        assert_eq!(cmd.args.get(1).map(String::as_str), Some("5"));
    }

    // External VPN interfaces are bypassed in both mangle and filter without matching sideveil-tun0.
    for iface in ["tun+", "wg+", "tailscale+"] {
        assert!(BYPASS_IFACES.contains(&iface));
        assert!(FILTER_EXEMPT_IFACES.contains(&iface));
        assert!(lines.contains(&format!(
            "/system/bin/iptables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -o {iface} -j RETURN"
        )));
        assert!(lines.contains(&format!(
            "/system/bin/iptables-legacy -w 5 -t filter -A SIDEVEIL_PROXY_FLT -o {iface} -j RETURN"
        )));
    }

    // Port 853 must no longer be bypassed in mangle; it is rejected in filter OUTPUT.
    assert!(!BYPASS_TCP_PORTS.contains(&"853"));
    assert!(
        !lines
            .iter()
            .any(|l| l.contains("-t mangle") && l.contains("--dport 853"))
    );
    assert!(lines.contains(&"/system/bin/iptables-legacy -w 5 -t filter -A SIDEVEIL_PROXY_FLT -p tcp --dport 853 -j REJECT --reject-with tcp-reset".to_owned()));
    assert!(lines.contains(&"/system/bin/iptables-legacy -w 5 -t filter -A SIDEVEIL_PROXY_FLT -p udp --dport 853 -j REJECT --reject-with icmp-port-unreachable".to_owned()));
    assert!(lines.contains(&"/system/bin/iptables-legacy -w 5 -t filter -A SIDEVEIL_PROXY_FLT -p udp --dport 443 -j REJECT --reject-with icmp-port-unreachable".to_owned()));

    // SIDEVEIL_PROXY_PRE starts with xt_socket local-socket RETURN + best-effort addrtype LOCAL RETURN.
    let pre_flush = lines
        .iter()
        .position(|l| l == "/system/bin/iptables-legacy -w 5 -t mangle -F SIDEVEIL_PROXY_PRE")
        .expect("PRE flush");
    assert_eq!(
        lines[pre_flush + 1],
        "/system/bin/iptables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_PRE -m socket -j RETURN"
    );
    assert_eq!(
        lines[pre_flush + 2],
        "/system/bin/iptables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_PRE -m addrtype --dst-type LOCAL -j RETURN"
    );
    assert!(plan[pre_flush + 2].allow_failure);

    // DNS port 53 must be marked & RETURNed strictly after loopback RETURN and before private LAN bypasses.
    let lo_ret_pos = lines
        .iter()
        .position(|l| l == "/system/bin/iptables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -d 127.0.0.0/8 -j RETURN")
        .expect("v4 loopback return");
    let dns_mark_pos = lines
        .iter()
        .position(|l| l == "/system/bin/iptables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -p udp --dport 53 -j MARK --set-xmark 0x00400000/0x0ff00000")
        .expect("v4 udp dns mark");
    let dns_ret_pos = lines
        .iter()
        .position(|l| l == "/system/bin/iptables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -p udp --dport 53 -j RETURN")
        .expect("v4 udp dns return");

    // IPv4 Fake-IP 198.18.0.0/16 must be explicitly marked before LAN bypasses.
    let fake_mark_pos = lines
        .iter()
        .position(|l| l == "/system/bin/iptables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -d 198.18.0.0/16 -p tcp -j MARK --set-xmark 0x00400000/0x0ff00000")
        .expect("v4 fake-ip mark");
    let lan_bypass_pos = lines
        .iter()
        .position(|l| l == "/system/bin/iptables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -d 192.168.0.0/16 -j RETURN")
        .expect("lan bypass");
    assert!(lo_ret_pos < dns_mark_pos);
    assert!(dns_mark_pos < dns_ret_pos);
    assert!(dns_ret_pos < lan_bypass_pos);
    assert!(fake_mark_pos < lan_bypass_pos);
    assert!(lines.contains(&"/system/bin/iptables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_PRE -p udp --dport 53 -j MARK --set-xmark 0x00400000/0x0ff00000".to_owned()));

    assert_eq!(
        lines.last().map(String::as_str),
        Some("/system/bin/iptables-legacy -w 5 -t filter -A OUTPUT -j SIDEVEIL_PROXY_FLT")
    );
}

#[test]
fn ipv6_apply_plan_marks_fc00_18_fake_ip_strictly_before_fc00_7_ula_bypass() {
    let plan = build_apply_plan(
        IpFamily::V6,
        TUN_DEVICE,
        "/system/bin/ip6tables-legacy",
        &RoutingPlanOptions::default(),
    );
    let lines: Vec<String> = plan.iter().map(joined).collect();

    assert_eq!(
        lines[0],
        "ip -6 route replace default dev sideveil-tun0 table 2024"
    );
    assert_eq!(
        lines[1],
        "ip -6 rule add fwmark 0x00400000/0x0ff00000 lookup 2024 pref 9000"
    );

    let lo6_ret_pos = lines
        .iter()
        .position(|l| l == "/system/bin/ip6tables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -d ::1/128 -j RETURN")
        .expect("v6 loopback return");
    let fe80_dns_ret_pos = lines
        .iter()
        .position(|l| l == "/system/bin/ip6tables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -d fe80::/10 -p udp --dport 53 -j RETURN")
        .expect("v6 fe80 dns return");
    let v6_dns_mark_pos = lines
        .iter()
        .position(|l| l == "/system/bin/ip6tables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -p udp --dport 53 -j MARK --set-xmark 0x00400000/0x0ff00000")
        .expect("v6 udp dns mark");
    let fake6_tcp_pos = lines
        .iter()
        .position(|l| l == "/system/bin/ip6tables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -d fc00::/18 -p tcp -j MARK --set-xmark 0x00400000/0x0ff00000")
        .expect("v6 fake-ip tcp mark");
    let fake6_ret_pos = lines
        .iter()
        .position(|l| l == "/system/bin/ip6tables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -d fc00::/18 -j RETURN")
        .expect("v6 fake-ip return");
    let ula_bypass_pos = lines
        .iter()
        .position(|l| l == "/system/bin/ip6tables-legacy -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -d fc00::/7 -j RETURN")
        .expect("v6 ula bypass");
    assert!(lo6_ret_pos < fe80_dns_ret_pos);
    assert!(fe80_dns_ret_pos < v6_dns_mark_pos);
    assert!(v6_dns_mark_pos < ula_bypass_pos);
    assert!(fake6_tcp_pos < fake6_ret_pos);
    assert!(fake6_ret_pos < ula_bypass_pos);

    // Filter OUTPUT rejects IPv6 Private DNS (853), link-local DNS (fe80::/10:53), and QUIC (443).
    assert!(lines.contains(&"/system/bin/ip6tables-legacy -w 5 -t filter -A SIDEVEIL_PROXY_FLT -p udp --dport 853 -j REJECT --reject-with icmp6-port-unreachable".to_owned()));
    assert!(lines.contains(&"/system/bin/ip6tables-legacy -w 5 -t filter -A SIDEVEIL_PROXY_FLT -d fe80::/10 -p udp --dport 53 -j REJECT --reject-with icmp6-port-unreachable".to_owned()));
    assert!(lines.contains(&"/system/bin/ip6tables-legacy -w 5 -t filter -A SIDEVEIL_PROXY_FLT -d fe80::/10 -p tcp --dport 53 -j REJECT --reject-with tcp-reset".to_owned()));
    assert!(lines.contains(&"/system/bin/ip6tables-legacy -w 5 -t filter -A SIDEVEIL_PROXY_FLT -p udp --dport 443 -j REJECT --reject-with icmp6-port-unreachable".to_owned()));
}

#[test]
fn quic_allow_mode_omits_udp_443_reject_and_ipv6_reject_plan_blocks_global_v6() {
    let opts = RoutingPlanOptions {
        quic_mode: QuicMode::Allow,
        ..RoutingPlanOptions::default()
    };
    let plan = build_apply_plan(IpFamily::V4, TUN_DEVICE, "iptables", &opts);
    let lines: Vec<String> = plan.iter().map(joined).collect();
    assert!(!lines.iter().any(|l| l.contains("--dport 443")));
    assert!(lines.iter().any(|l| l.contains("--dport 853")));

    let v6_reject: Vec<String> = build_ipv6_reject_plan("ip6tables")
        .iter()
        .map(joined)
        .collect();
    assert!(v6_reject.contains(&"ip6tables -w 5 -t filter -A SIDEVEIL_PROXY_FLT -m mark --mark 0x00200000/0x0ff00000 -j RETURN".to_owned()));
    assert!(v6_reject.contains(&"ip6tables -w 5 -t filter -A SIDEVEIL_PROXY_FLT -d fe80::/10 -p udp --dport 53 -j REJECT --reject-with icmp6-port-unreachable".to_owned()));
    assert!(v6_reject.contains(
        &"ip6tables -w 5 -t filter -A SIDEVEIL_PROXY_FLT -d fc00::/7 -j RETURN".to_owned()
    ));
    assert!(v6_reject.contains(&"ip6tables -w 5 -t filter -A SIDEVEIL_PROXY_FLT -j REJECT --reject-with icmp6-adm-prohibited".to_owned()));
}

#[test]
fn per_app_bypass_and_allowlist_emit_uid_owner_rules() {
    let bypass_opts = RoutingPlanOptions {
        quic_mode: QuicMode::Reject,
        app_routing_mode: AppRoutingMode::Bypass,
        app_uids: vec![10234, 99_910_234],
    };
    let bypass_lines: Vec<String> =
        build_apply_plan(IpFamily::V4, TUN_DEVICE, "iptables", &bypass_opts)
            .iter()
            .map(joined)
            .collect();
    assert!(
        bypass_lines.contains(
            &"iptables -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -m owner --uid-owner 10234 -j RETURN"
                .to_owned()
        )
    );
    assert!(bypass_lines.contains(&"iptables -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -m owner --uid-owner 99910234 -j RETURN".to_owned()));
    let bypass_dns = bypass_lines
        .iter()
        .position(|l| l == "iptables -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -p udp --dport 53 -j MARK --set-xmark 0x00400000/0x0ff00000")
        .expect("bypass dns mark");
    let bypass_lan = bypass_lines
        .iter()
        .position(|l| {
            l == "iptables -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -d 192.168.0.0/16 -j RETURN"
        })
        .expect("bypass lan return");
    assert!(bypass_dns < bypass_lan);

    let allow_opts = RoutingPlanOptions {
        quic_mode: QuicMode::Reject,
        app_routing_mode: AppRoutingMode::Allowlist,
        app_uids: vec![10234],
    };
    let allow_lines: Vec<String> =
        build_apply_plan(IpFamily::V4, TUN_DEVICE, "iptables", &allow_opts)
            .iter()
            .map(joined)
            .collect();
    let allow_dns = allow_lines
        .iter()
        .position(|l| l == "iptables -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -p udp --dport 53 -j MARK --set-xmark 0x00400000/0x0ff00000")
        .expect("allowlist dns mark");
    let allow_lan = allow_lines
        .iter()
        .position(|l| {
            l == "iptables -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -d 192.168.0.0/16 -j RETURN"
        })
        .expect("allowlist lan return");
    assert!(allow_dns < allow_lan);
    assert!(allow_lines.contains(&"iptables -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -m owner --uid-owner 10234 -p tcp -j MARK --set-xmark 0x00400000/0x0ff00000".to_owned()));
    assert!(!allow_lines.contains(&"iptables -w 5 -t mangle -A SIDEVEIL_PROXY_OUT -p tcp -j MARK --set-xmark 0x00400000/0x0ff00000".to_owned()));
}

#[test]
fn rule_del_cleans_both_9000_and_legacy_15000_and_canary_parsers_validate() {
    let v4_dels: Vec<String> = build_all_rule_del_args(IpFamily::V4)
        .into_iter()
        .map(|a| a.join(" "))
        .collect();
    assert_eq!(
        v4_dels,
        vec![
            "rule del fwmark 0x00400000/0x0ff00000 lookup 2024 pref 9000",
            "rule del fwmark 0x00400000/0x0ff00000 lookup 2024 pref 15000",
            "rule del fwmark 0x00400000/0xfff00000 lookup 2024 pref 9000",
            "rule del fwmark 0x00400000/0xfff00000 lookup 2024 pref 15000",
            "rule del oif sideveil-tun0 lookup 2022",
        ]
    );
    let v6_dels: Vec<String> = build_all_rule_del_args(IpFamily::V6)
        .into_iter()
        .map(|a| a.join(" "))
        .collect();
    assert_eq!(
        v6_dels,
        vec![
            "-6 rule del fwmark 0x00400000/0x0ff00000 lookup 2024 pref 9000",
            "-6 rule del fwmark 0x00400000/0x0ff00000 lookup 2024 pref 15000",
            "-6 rule del fwmark 0x00400000/0xfff00000 lookup 2024 pref 9000",
            "-6 rule del fwmark 0x00400000/0xfff00000 lookup 2024 pref 15000",
            "-6 rule del oif sideveil-tun0 lookup 2022",
        ]
    );
    assert_eq!(
        build_route_flush_args(IpFamily::V6).join(" "),
        "-6 route flush table 2024"
    );

    assert!(is_link_flags_up(
        "42: sideveil-tun0: <POINTOPOINT,MULTICAST,NOARP,UP,LOWER_UP> mtu 1500 state UNKNOWN"
    ));
    assert!(!is_link_flags_up(
        "42: sideveil-tun0: <POINTOPOINT,NOARP> mtu 1500 state DOWN"
    ));
    assert!(has_policy_rule(
        "0:\tfrom all lookup local\n9000:\tfrom all fwmark 0x400000/0x0ff00000 lookup 2024\n",
        "9000",
        "2024"
    ));
    assert!(!has_policy_rule(
        "15000:\tfrom all lookup 2024\n",
        "9000",
        "2024"
    ));
}
