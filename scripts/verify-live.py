#!/usr/bin/env python3
"""Non-destructive live verification suite for SideVeil Proxy on Android devices.

Supports Strata container SSH (`--ssh`), ADB serial (`--adb`), or on-device local
root (`--local`). Never mutates real user subscriptions or proxy enablement state.
"""

from __future__ import annotations

import argparse
import json
import os
import shlex
import subprocess
import sys
from dataclasses import dataclass

MOD_DIR = "/data/adb/modules/sideveil_proxy"
PLUGIN_DIR = "/data/system/sideveil/plugins/sideveil.proxy"
DATA_DIR = "/data/system/sideveil/data/sideveil.proxy"
CONTROL_SOCK = "/data/adb/sideveil/run/sideveil-proxy.sock"
HUB_SOCK = "/data/system/sideveil/run/hub.sock"
DAEMON_BIN = f"{MOD_DIR}/bin/sideveil-proxy-daemon"


@dataclass
class CheckResult:
    name: str
    ok: bool
    detail: str


class DeviceRunner:
    def __init__(self, transport: str, target: str, ssh_port: int) -> None:
        self.transport = transport
        self.target = target
        self.ssh_port = ssh_port

    def run(self, shell_cmd: str, timeout: int = 20) -> subprocess.CompletedProcess[str]:
        if self.transport == "local":
            if os.path.exists("/usr/local/bin/host-exec"):
                cmd = ["/usr/local/bin/host-exec", "/system/bin/sh", "-c", shell_cmd]
            else:
                cmd = ["/system/bin/sh", "-c", shell_cmd]
        elif self.transport == "ssh":
            host = self.target if "@" in self.target else f"root@{self.target}"
            cmd = [
                "ssh",
                "-p",
                str(self.ssh_port),
                "-o",
                "BatchMode=yes",
                "-o",
                "ConnectTimeout=6",
                host,
                f"host-exec /system/bin/sh -c {shlex.quote(shell_cmd)}",
            ]
        else:
            cmd = [
                "adb",
                "-s",
                self.target,
                "shell",
                f"su -c {shlex.quote(shell_cmd)}",
            ]
        return subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, check=False)

    def rpc(self, method: str, params: dict | None = None) -> tuple[bool, dict | str]:
        args = f"{shlex.quote(DAEMON_BIN)} rpc {shlex.quote(method)}"
        if params is not None:
            args += f" --params {shlex.quote(json.dumps(params))}"
        res = self.run(args, timeout=25)
        if res.returncode != 0:
            return False, (res.stderr.strip() or res.stdout.strip() or f"exit={res.returncode}")
        try:
            env = json.loads(res.stdout.strip().splitlines()[-1])
        except (IndexError, json.JSONDecodeError) as exc:
            return False, f"invalid JSON-RPC response: {exc}"
        if env.get("error"):
            return False, f"RPC error {env['error']}"
        return True, env.get("result", {})


def check_artifacts(runner: DeviceRunner) -> CheckResult:
    required = [
        f"{MOD_DIR}/module.prop",
        f"{MOD_DIR}/service.sh",
        f"{MOD_DIR}/bin/sideveil-proxy-daemon",
        f"{MOD_DIR}/bin/mihomo",
        f"{MOD_DIR}/webroot/index.html",
        f"{PLUGIN_DIR}/manifest.json",
        f"{PLUGIN_DIR}/web/index.html",
    ]
    script = " && ".join(f"[ -e {shlex.quote(p)} ]" for p in required)
    res = runner.run(script)
    if res.returncode == 0:
        return CheckResult("module_and_webui_files", True, f"all {len(required)} required paths present")
    missing_check = "; ".join(f"[ -e {shlex.quote(p)} ] || echo {shlex.quote(p)}" for p in required)
    missing = [line for line in runner.run(missing_check).stdout.splitlines() if line.strip()]
    return CheckResult("module_and_webui_files", False, f"missing: {', '.join(missing)}")


def check_daemon_and_sockets(runner: DeviceRunner) -> CheckResult:
    cmd = (
        f"pid=$(pgrep -f 'sideveil-proxy-daemon' | head -n 1); "
        f"sock_mode=$(stat -c '%a' {shlex.quote(CONTROL_SOCK)} 2>/dev/null || echo missing); "
        f"data_mode=$(stat -c '%a' {shlex.quote(DATA_DIR)} 2>/dev/null || echo missing); "
        f"hub_ok=$([ -S {shlex.quote(HUB_SOCK)} ] && echo yes || echo no); "
        f"echo \"pid=$pid sock=$sock_mode data=$data_mode hub=$hub_ok\""
    )
    res = runner.run(cmd)
    out = res.stdout.strip()
    ok = res.returncode == 0 and "pid=" in out and "pid= " not in out and "sock=600" in out and "data=700" in out
    return CheckResult("daemon_and_socket_perms", ok, out or res.stderr.strip())


def check_read_only_rpcs(runner: DeviceRunner) -> list[CheckResult]:
    results: list[CheckResult] = []
    status_ok, status = runner.rpc("proxy.getStatus")
    if status_ok and isinstance(status, dict):
        detail = (
            f"running={status.get('running')} coreAvailable={status.get('coreAvailable')} "
            f"coreVersion={status.get('coreVersion')} mode={status.get('proxyMode')} "
            f"port={status.get('mixedPort')}"
        )
        results.append(CheckResult("rpc_get_status", bool(status.get("coreAvailable")), detail))
    else:
        results.append(CheckResult("rpc_get_status", False, str(status)))

    for name, method in [
        ("rpc_get_settings", "proxy.getSettings"),
        ("rpc_subscription_list", "subscription.list"),
        ("rpc_nodes_list", "nodes.list"),
        ("rpc_core_update_status", "core.getUpdateStatus"),
    ]:
        ok, payload = runner.rpc(method)
        if ok and isinstance(payload, dict):
            if method == "subscription.list":
                subs = payload.get("subscriptions", [])
                detail = f"count={len(subs)} active={bool(payload.get('activeId'))}"
            elif method == "nodes.list":
                detail = f"groups={len(payload.get('groups', []))} live={payload.get('live')}"
            elif method == "core.getUpdateStatus":
                info = payload.get("info", {})
                detail = f"phase={payload.get('phase')} override={info.get('usingOverride')} backup={info.get('hasBackup')}"
            else:
                adv = payload.get("advanced", {})
                app = payload.get("appRouting", {})
                detail = f"ipv6={adv.get('ipv6')} stack={adv.get('tunStack')} dns={adv.get('dnsEnhancedMode')} appMode={app.get('mode')}"
            results.append(CheckResult(name, True, detail))
        else:
            results.append(CheckResult(name, False, str(payload)))
    return results


def check_diagnostics_and_routing(runner: DeviceRunner) -> CheckResult:
    ok, payload = runner.rpc("proxy.runDiagnostics")
    if not ok or not isinstance(payload, dict):
        return CheckResult("rpc_run_diagnostics", False, str(payload))
    items = payload.get("items", [])
    summary = ", ".join(f"{it.get('id')}={it.get('status')}" for it in items if isinstance(it, dict))
    return CheckResult("rpc_run_diagnostics", len(items) == 6, summary or "empty diagnostics")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Non-destructive SideVeil Proxy live verification")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--ssh", help="Strata SSH target (host or user@host)")
    group.add_argument("--adb", help="ADB device serial")
    group.add_argument("--local", action="store_true", help="Run locally on device")
    parser.add_argument("--ssh-port", type=int, default=int(os.environ.get("STRATA_SSH_PORT", "2222")))
    parser.add_argument("--diagnostics", action="store_true", help="Also run live proxy.runDiagnostics")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if args.local:
        runner = DeviceRunner("local", "", args.ssh_port)
    elif args.ssh:
        runner = DeviceRunner("ssh", args.ssh, args.ssh_port)
    elif args.adb:
        runner = DeviceRunner("adb", args.adb, args.ssh_port)
    else:
        print("Error: specify --ssh <target>, --adb <serial>, or --local", file=sys.stderr)
        return 2

    checks = [
        check_artifacts(runner),
        check_daemon_and_sockets(runner),
        *check_read_only_rpcs(runner),
    ]
    if args.diagnostics:
        checks.append(check_diagnostics_and_routing(runner))

    failed = 0
    for item in checks:
        mark = "PASS" if item.ok else "FAIL"
        print(f"[{mark}] {item.name}: {item.detail}")
        if not item.ok:
            failed += 1
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
