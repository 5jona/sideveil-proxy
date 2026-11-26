//! Command execution, `iptables-legacy`/`ip6tables-legacy` binary resolution,
//! and output parsing helpers for Android TUN policy routing.

use std::path::Path;

use tokio::process::Command;

use super::RoutingError;
use super::plan::CmdSpec;

pub(super) async fn execute_plan(plan: &[CmdSpec]) -> Result<(), RoutingError> {
    for step in plan {
        let arg_refs: Vec<&str> = step.args.iter().map(String::as_str).collect();
        if step.allow_failure {
            let _ = run_cmd_ok(&step.program, &arg_refs).await;
        } else {
            run_cmd(&step.program, &arg_refs).await?;
        }
    }
    Ok(())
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
