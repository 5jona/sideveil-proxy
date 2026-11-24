//! Mangle `OUTPUT`/`PREROUTING` chain builder with dual-stack Fake-IP marking and per-app UID rules.

use proxy_core::types::AppRoutingMode;

use super::{
    BYPASS_IFACES, BYPASS_TCP_PORTS, CmdSpec, RoutingPlanOptions, ipt_best_effort, ipt_must,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn push_mangle_chain(
    cmds: &mut Vec<CmdSpec>,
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
            }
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
