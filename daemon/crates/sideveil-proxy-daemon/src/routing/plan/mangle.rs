//! Mangle `OUTPUT`/`PREROUTING` chain builder with dual-stack Fake-IP marking and per-app UID rules.

use proxy_core::types::AppRoutingMode;

use super::{
    BYPASS_IFACES, BYPASS_TCP_PORTS, CmdSpec, IpFamily, RoutingPlanOptions, ipt_best_effort,
    ipt_must,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn push_mangle_chain(
    cmds: &mut Vec<CmdSpec>,
    family: IpFamily,
    ipt_bin: &str,
    chain: &str,
    is_output: bool,
    fake_ip_cidr: &str,
    cidrs: &[&str],
    bypass_mark: &str,
    tun_mark: &str,
    opts: &RoutingPlanOptions,
) {
    let m = |args: &[&str]| ipt_must(ipt_bin, args);
    cmds.push(ipt_best_effort(ipt_bin, &["-t", "mangle", "-N", chain]));
    cmds.push(m(&["-t", "mangle", "-F", chain]));

    if !is_output {
        // Protect locally-terminated sockets (e.g. inbound WAN replies to Mihomo or SSH)
        // in PREROUTING; `xt_socket` is built into Android GKI whereas `xt_addrtype` is optional.
        cmds.push(m(&[
            "-t", "mangle", "-A", chain, "-m", "socket", "-j", "RETURN",
        ]));
        cmds.push(ipt_best_effort(
            ipt_bin,
            &[
                "-t",
                "mangle",
                "-A",
                chain,
                "-m",
                "addrtype",
                "--dst-type",
                "LOCAL",
                "-j",
                "RETURN",
            ],
        ));
    }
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

    // Keep loopback traffic off TUN before hijacking DNS port 53 (so local resolvers such as
    // `127.0.0.1:1053` never loop back into TUN).
    let loopback_cidr = match family {
        IpFamily::V4 => "127.0.0.0/8",
        IpFamily::V6 => "::1/128",
    };
    cmds.push(m(&[
        "-t",
        "mangle",
        "-A",
        chain,
        "-d",
        loopback_cidr,
        "-j",
        "RETURN",
    ]));

    push_dns_and_fake_ip_rules(cmds, family, ipt_bin, chain, fake_ip_cidr, tun_mark);

    for cidr in cidrs {
        if *cidr == loopback_cidr {
            continue;
        }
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

    if is_output {
        push_output_mark_rules(cmds, ipt_bin, chain, tun_mark, opts);
    } else if opts.app_routing_mode != AppRoutingMode::Allowlist {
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
}

fn push_dns_and_fake_ip_rules(
    cmds: &mut Vec<CmdSpec>,
    family: IpFamily,
    ipt_bin: &str,
    chain: &str,
    fake_ip_cidr: &str,
    tun_mark: &str,
) {
    let m = |args: &[&str]| ipt_must(ipt_bin, args);
    // Hijack DNS (udp/tcp 53) into TUN BEFORE private LAN BYPASS_CIDRS so queries directed to
    // Wi-Fi router gateways (e.g. 192.168.x.1:53 or ULA fd00::1:53) enter Mihomo DNS instead of
    // bypassing TUN. For IPv6 link-local (fe80::/10), return here to avoid oif scope conflicts
    // and let IPv6 `SIDEVEIL_PROXY_FLT` fast-reject so `netd` falls back to hijacked DNS.
    if family == IpFamily::V6 {
        for proto in ["udp", "tcp"] {
            cmds.push(m(&[
                "-t",
                "mangle",
                "-A",
                chain,
                "-d",
                "fe80::/10",
                "-p",
                proto,
                "--dport",
                "53",
                "-j",
                "RETURN",
            ]));
        }
    }
    for proto in ["udp", "tcp"] {
        cmds.push(m(&[
            "-t",
            "mangle",
            "-A",
            chain,
            "-p",
            proto,
            "--dport",
            "53",
            "-j",
            "MARK",
            "--set-xmark",
            tun_mark,
        ]));
        cmds.push(m(&[
            "-t", "mangle", "-A", chain, "-p", proto, "--dport", "53", "-j", "RETURN",
        ]));
    }

    // Explicitly route IPv4/IPv6 Fake-IP pools into TUN BEFORE ULA/LAN bypass CIDRs
    // so `fc00::/18` enters TUN while local `fc00::/7` ULA traffic still bypasses cleanly.
    for proto in ["tcp", "udp"] {
        cmds.push(m(&[
            "-t",
            "mangle",
            "-A",
            chain,
            "-d",
            fake_ip_cidr,
            "-p",
            proto,
            "-j",
            "MARK",
            "--set-xmark",
            tun_mark,
        ]));
    }
    cmds.push(m(&[
        "-t",
        "mangle",
        "-A",
        chain,
        "-d",
        fake_ip_cidr,
        "-j",
        "RETURN",
    ]));
}

fn push_output_mark_rules(
    cmds: &mut Vec<CmdSpec>,
    ipt_bin: &str,
    chain: &str,
    tun_mark: &str,
    opts: &RoutingPlanOptions,
) {
    let m = |args: &[&str]| ipt_must(ipt_bin, args);
    match opts.app_routing_mode {
        AppRoutingMode::Off => {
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
        AppRoutingMode::Bypass => {
            for uid in &opts.app_uids {
                let uid_str = uid.to_string();
                cmds.push(m(&[
                    "-t",
                    "mangle",
                    "-A",
                    chain,
                    "-m",
                    "owner",
                    "--uid-owner",
                    &uid_str,
                    "-j",
                    "RETURN",
                ]));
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
        AppRoutingMode::Allowlist => {
            for uid in &opts.app_uids {
                let uid_str = uid.to_string();
                for proto in ["tcp", "udp"] {
                    cmds.push(m(&[
                        "-t",
                        "mangle",
                        "-A",
                        chain,
                        "-m",
                        "owner",
                        "--uid-owner",
                        &uid_str,
                        "-p",
                        proto,
                        "-j",
                        "MARK",
                        "--set-xmark",
                        tun_mark,
                    ]));
                }
            }
        }
    }
}
