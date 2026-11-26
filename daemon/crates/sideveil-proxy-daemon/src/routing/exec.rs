//! Command execution, `iptables-legacy`/`ip6tables-legacy` binary resolution,
//! and output parsing helpers for Android TUN policy routing.

use std::fmt::Write as _;
use std::path::Path;
use std::process::Stdio;

use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use super::RoutingError;
use super::plan::CmdSpec;

pub(super) async fn execute_plan(plan: &[CmdSpec]) -> Result<(), RoutingError> {
    let mut idx = 0;
    while idx < plan.len() {
        let step = &plan[idx];
        if step.program == "ip" && !step.allow_failure {
            let start = idx;
            while idx < plan.len() && plan[idx].program == "ip" && !plan[idx].allow_failure {
                idx += 1;
            }
            execute_ip_chunk(&plan[start..idx]).await?;
            continue;
        }
        if is_batchable_iptables_step(step) {
            let program = step.program.as_str();
            let start = idx;
            while idx < plan.len()
                && plan[idx].program == program
                && is_batchable_iptables_step(&plan[idx])
            {
                idx += 1;
            }
            execute_iptables_chunk(program, &plan[start..idx]).await?;
            continue;
        }
        execute_single_step(step).await?;
        idx += 1;
    }
    Ok(())
}

async fn execute_single_step(step: &CmdSpec) -> Result<(), RoutingError> {
    let arg_refs: Vec<&str> = step.args.iter().map(String::as_str).collect();
    if step.allow_failure {
        let _ = run_cmd_ok(&step.program, &arg_refs).await;
    } else {
        run_cmd(&step.program, &arg_refs).await?;
    }
    Ok(())
}

async fn execute_ip_chunk(steps: &[CmdSpec]) -> Result<(), RoutingError> {
    if steps.len() >= 2 {
        let script = build_ip_batch_script(steps);
        if run_cmd_with_stdin("ip", &["-batch", "-"], &script)
            .await
            .is_ok()
        {
            return Ok(());
        }
    }
    for step in steps {
        execute_single_step(step).await?;
    }
    Ok(())
}

async fn execute_iptables_chunk(program: &str, steps: &[CmdSpec]) -> Result<(), RoutingError> {
    if steps.len() >= 2
        && let Some(restore_bin) = resolve_iptables_restore_bin(program)
        && let Some(script) = build_iptables_restore_script(steps)
        && run_cmd_with_stdin(restore_bin, &["-w", "5", "--noflush"], &script)
            .await
            .is_ok()
    {
        return Ok(());
    }
    for step in steps {
        execute_single_step(step).await?;
    }
    Ok(())
}

fn is_iptables_program(program: &str) -> bool {
    program.ends_with("iptables")
        || program.ends_with("iptables-legacy")
        || program.ends_with("ip6tables")
        || program.ends_with("ip6tables-legacy")
}

fn is_batchable_iptables_step(step: &CmdSpec) -> bool {
    if !is_iptables_program(&step.program) {
        return false;
    }
    if !step.allow_failure {
        return true;
    }
    matches!(
        parse_iptables_step(&step.args),
        Some((_, rest)) if matches!(rest.as_slice(), ["-N", _])
    )
}

fn parse_iptables_step(args: &[String]) -> Option<(&str, Vec<&str>)> {
    let mut table = "filter";
    let mut rest = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "-w" {
            i += 2;
            continue;
        }
        if arg == "-t" {
            table = args.get(i + 1)?.as_str();
            i += 2;
            continue;
        }
        rest.push(arg);
        i += 1;
    }
    Some((table, rest))
}

pub(super) fn build_ip_batch_script(steps: &[CmdSpec]) -> String {
    let mut out = String::new();
    for step in steps {
        let _ = writeln!(out, "{}", step.args.join(" "));
    }
    out
}

pub(super) fn build_iptables_restore_script(steps: &[CmdSpec]) -> Option<String> {
    let mut out = String::new();
    let mut current_table: Option<&str> = None;
    for step in steps {
        let (table, rest) = parse_iptables_step(&step.args)?;
        if current_table != Some(table) {
            if current_table.is_some() {
                out.push_str("COMMIT\n");
            }
            let _ = writeln!(out, "*{table}");
            current_table = Some(table);
        }
        if step.allow_failure {
            if let ["-N", chain] = rest.as_slice() {
                let _ = writeln!(out, ":{chain} - [0:0]");
            } else {
                return None;
            }
        } else {
            let _ = writeln!(out, "{}", rest.join(" "));
        }
    }
    if current_table.is_some() {
        out.push_str("COMMIT\n");
    }
    Some(out)
}

fn resolve_iptables_restore_bin(ipt_bin: &str) -> Option<&'static str> {
    match ipt_bin {
        "/system/bin/iptables-legacy" => Path::new("/system/bin/iptables-legacy-restore")
            .exists()
            .then_some("/system/bin/iptables-legacy-restore"),
        "/system/bin/iptables" => Path::new("/system/bin/iptables-restore")
            .exists()
            .then_some("/system/bin/iptables-restore"),
        "/system/bin/ip6tables-legacy" => Path::new("/system/bin/ip6tables-legacy-restore")
            .exists()
            .then_some("/system/bin/ip6tables-legacy-restore"),
        "/system/bin/ip6tables" => Path::new("/system/bin/ip6tables-restore")
            .exists()
            .then_some("/system/bin/ip6tables-restore"),
        "iptables" => Some("iptables-restore"),
        "ip6tables" => Some("ip6tables-restore"),
        _ => None,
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

pub(super) fn resolve_iptables_bin() -> &'static str {
    if Path::new("/system/bin/iptables-legacy").exists() {
        "/system/bin/iptables-legacy"
    } else if Path::new("/system/bin/iptables").exists() {
        "/system/bin/iptables"
    } else {
        "iptables"
    }
}

pub(super) fn resolve_ip6tables_bin() -> &'static str {
    if Path::new("/system/bin/ip6tables-legacy").exists() {
        "/system/bin/ip6tables-legacy"
    } else if Path::new("/system/bin/ip6tables").exists() {
        "/system/bin/ip6tables"
    } else {
        "ip6tables"
    }
}

pub(super) async fn run_cmd(program: &str, args: &[&str]) -> Result<(), RoutingError> {
    let _ = run_cmd_stdout(program, args).await?;
    Ok(())
}

pub(super) async fn run_cmd_stdout(program: &str, args: &[&str]) -> Result<String, RoutingError> {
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

pub(super) async fn run_cmd_ok(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .output()
        .await
        .is_ok_and(|out| out.status.success())
}

async fn run_cmd_with_stdin(
    program: &str,
    args: &[&str],
    stdin_payload: &str,
) -> Result<(), RoutingError> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| RoutingError::Command {
            cmd: format!("{program} {}", args.join(" ")),
            detail: e.to_string(),
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(stdin_payload.as_bytes())
            .await
            .map_err(|e| RoutingError::Command {
                cmd: format!("{program} {}", args.join(" ")),
                detail: e.to_string(),
            })?;
    }
    let output = child
        .wait_with_output()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::TUN_DEVICE;
    use crate::routing::plan::{
        IpFamily, RoutingPlanOptions, build_apply_plan, build_ipv6_reject_plan,
    };

    #[test]
    fn ip_batch_script_preserves_order_and_v6_flags() {
        let v4 = build_apply_plan(
            IpFamily::V4,
            TUN_DEVICE,
            "iptables",
            &RoutingPlanOptions::default(),
        );
        let v4_ip: Vec<CmdSpec> = v4.into_iter().take_while(|c| c.program == "ip").collect();
        let script = build_ip_batch_script(&v4_ip);
        assert_eq!(
            script,
            "link set dev sideveil-tun0 up\n\
             route replace default dev sideveil-tun0 table 2024\n\
             rule add fwmark 0x00400000/0x0ff00000 lookup 2024 pref 9000\n"
        );
    }

    #[test]
    fn iptables_restore_script_batches_chains_and_skips_best_effort_addrtype() {
        let plan = build_apply_plan(
            IpFamily::V4,
            TUN_DEVICE,
            "iptables",
            &RoutingPlanOptions::default(),
        );
        let ipt_steps: Vec<&CmdSpec> = plan.iter().filter(|c| c.program == "iptables").collect();
        // Only the optional `addrtype` probe should be non-batchable.
        let non_batchable: Vec<&&CmdSpec> = ipt_steps
            .iter()
            .filter(|c| !is_batchable_iptables_step(c))
            .collect();
        assert_eq!(non_batchable.len(), 1);
        assert!(non_batchable[0].args.iter().any(|a| a == "addrtype"));

        let reject_plan = build_ipv6_reject_plan("ip6tables");
        assert!(reject_plan.iter().all(is_batchable_iptables_step));
        let script = build_iptables_restore_script(&reject_plan).expect("restore script");
        assert!(
            script.starts_with("*filter\n:SIDEVEIL_PROXY_FLT - [0:0]\n-F SIDEVEIL_PROXY_FLT\n")
        );
        assert!(script.ends_with("-A OUTPUT -j SIDEVEIL_PROXY_FLT\nCOMMIT\n"));
        assert_eq!(
            resolve_iptables_restore_bin("iptables"),
            Some("iptables-restore")
        );
        assert_eq!(
            resolve_iptables_restore_bin("ip6tables"),
            Some("ip6tables-restore")
        );
    }
}
