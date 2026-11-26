#!/usr/bin/env bash
#
# Hot-reload development deployment script for SideVeil Proxy.
# Supports full, --webui-only, and --daemon-only deployments over SSH, ADB, or locally on-device.
#

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
MODULE_DIR="${ROOT_DIR}/module"
STAGE_OUT_DIR="${ROOT_DIR}/out/stage"
MODULE_ID="sideveil_proxy"
REMOTE_MOD_DIR="/data/adb/modules/${MODULE_ID}"
REMOTE_PLUGIN_DIR="/data/system/sideveil/plugins/sideveil.proxy"
REMOTE_DATA_DIR="/data/system/sideveil/data/sideveil.proxy"

SKIP_BUILD=0
LOCAL_MODE=0
LOCAL_TRANSPORT=""
TRANSPORT=""
DEPLOY_MODE="full"
SSH_TARGET="${SSH_TARGET:-${STRATA_SSH_HOST:-}}"
SSH_PORT="${SSH_PORT:-${STRATA_SSH_PORT:-2222}}"
ADB_SERIAL=""
ADB_LOCAL_PORT=""
ADB_SSH_ISOLATED=0
SSH_OPTS=()
TMP_FILES=()

cleanup() {
    local f
    for f in "${TMP_FILES[@]:-}"; do
        [ -n "${f}" ] && rm -rf "${f}" 2>/dev/null || true
    done
    if [ "${ADB_SSH_ISOLATED}" -eq 1 ] && [ -n "${SSH_TARGET}" ] && [ "${#SSH_OPTS[@]}" -gt 0 ]; then
        ssh "${SSH_OPTS[@]}" -O exit "${SSH_TARGET}" >/dev/null 2>&1 || true
    fi
    if [ -n "${ADB_SERIAL}" ] && [ -n "${ADB_LOCAL_PORT}" ]; then
        adb -s "${ADB_SERIAL}" forward --remove "tcp:${ADB_LOCAL_PORT}" >/dev/null 2>&1 || true
    fi
}
trap cleanup EXIT

usage() {
    cat <<'EOF'
Usage: ./scripts/reload.sh [--ssh <host>] [--ssh-port <port>] [--adb <serial>] [--local] [--skip-build] [--webui-only|--daemon-only]
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --skip-build) SKIP_BUILD=1; shift ;;
        --local) LOCAL_MODE=1; SSH_TARGET=""; ADB_SERIAL=""; shift ;;
        --ssh) SSH_TARGET="$2"; ADB_SERIAL=""; LOCAL_MODE=0; shift 2 ;;
        --ssh-port) SSH_PORT="$2"; shift 2 ;;
        --adb) ADB_SERIAL="$2"; SSH_TARGET=""; LOCAL_MODE=0; shift 2 ;;
        --webui-only) DEPLOY_MODE="webui"; shift ;;
        --daemon-only) DEPLOY_MODE="daemon"; shift ;;
        -h|--help) usage; exit 0 ;;
        *) SSH_TARGET="$1"; ADB_SERIAL=""; LOCAL_MODE=0; shift ;;
    esac
done

if [ "$LOCAL_MODE" -eq 0 ] && [ -z "$SSH_TARGET" ] && [ -z "$ADB_SERIAL" ]; then
    if [ -n "${STRATA_ADB_SERIAL:-}" ]; then ADB_SERIAL="${STRATA_ADB_SERIAL}"
    elif [ -x /usr/local/bin/host-exec ]; then LOCAL_MODE=1; LOCAL_TRANSPORT="host-exec"
    elif [ -x /system/bin/getprop ] && [ "$(id -u)" -eq 0 ]; then LOCAL_MODE=1; LOCAL_TRANSPORT="local"
    else echo "[!] Error: Specify --ssh <target>, --adb <serial>, or --local." >&2; exit 1; fi
elif [ "$LOCAL_MODE" -eq 1 ]; then
    if [ -x /usr/local/bin/host-exec ]; then LOCAL_TRANSPORT="host-exec"
    elif [ -x /system/bin/getprop ] && [ "$(id -u)" -eq 0 ]; then LOCAL_TRANSPORT="local"
    else echo "[!] Error: --local requires on-device host-exec or Android root." >&2; exit 1; fi
fi

if [ "$LOCAL_MODE" -eq 1 ]; then
    TRANSPORT="local"
elif [ -n "$ADB_SERIAL" ]; then
    ADB_LOCAL_PORT="$(adb -s "${ADB_SERIAL}" forward tcp:0 "tcp:${SSH_PORT}" 2>/dev/null | tr -d '\r\n' || true)"
    if [[ "${ADB_LOCAL_PORT}" =~ ^[0-9]+$ ]] && ssh -p "${ADB_LOCAL_PORT}" -o BatchMode=yes -o ConnectTimeout=4 \
        -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR root@127.0.0.1 true >/dev/null 2>&1; then
        echo "[*] Using isolated ADB forward (${ADB_SERIAL} -> 127.0.0.1:${ADB_LOCAL_PORT})..."
        TRANSPORT="ssh"; SSH_TARGET="root@127.0.0.1"; SSH_PORT="${ADB_LOCAL_PORT}"; ADB_SSH_ISOLATED=1
    else
        echo "[*] Container SSH unavailable over ADB forward; falling back to adb -s ${ADB_SERIAL} su..."
        TRANSPORT="adb"
    fi
else
    TRANSPORT="ssh"
fi

if [ "$TRANSPORT" = "ssh" ]; then
    [[ "$SSH_TARGET" != *@* ]] && SSH_TARGET="root@${SSH_TARGET}"
    SSH_CONTROL_DIR="${XDG_RUNTIME_DIR:-/tmp}/sideveil-proxy-ssh-$(id -u)"
    mkdir -p "${SSH_CONTROL_DIR}" && chmod 0700 "${SSH_CONTROL_DIR}"
    SSH_OPTS=(-p "${SSH_PORT}" -o BatchMode=yes -o ConnectTimeout=6 -o ControlMaster=auto -o ControlPersist=60)
    if [ "${ADB_SSH_ISOLATED}" -eq 1 ]; then
        SSH_OPTS+=(-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o "ControlPath=${SSH_CONTROL_DIR}/ctrl-adb-$$-%r@%h:%p")
    else
        SSH_OPTS+=(-o StrictHostKeyChecking=accept-new -o "ControlPath=${SSH_CONTROL_DIR}/ctrl-%r@%h:%p")
    fi
fi

exec_remote() {
    local cmd="$*"
    case "$TRANSPORT" in
        local)
            if [ "$LOCAL_TRANSPORT" = "host-exec" ]; then
                printf '%s\n' "$cmd" | /usr/local/bin/host-exec /system/bin/sh -s
            else
                /system/bin/sh -c "$cmd"
            fi
            ;;
        ssh)
            printf '%s\n' "$cmd" | ssh "${SSH_OPTS[@]}" "$SSH_TARGET" "host-exec /system/bin/sh -s"
            ;;
        adb)
            printf '%s\n' "$cmd" | adb -s "${ADB_SERIAL}" shell "su -c '/system/bin/sh -s'"
            ;;
    esac
}

push_file() {
    local src="$1"
    local dst="$2"
    local mode="$3"
    local dst_dir tmp_remote
    dst_dir="$(dirname "$dst")"
    case "$TRANSPORT" in
        local)
            if [ "$LOCAL_TRANSPORT" = "host-exec" ]; then
                /usr/local/bin/host-exec /system/bin/sh -c \
                    "mkdir -p '${dst_dir}' && cat > '${dst}.new' && chmod ${mode} '${dst}.new' && mv -f '${dst}.new' '${dst}'" \
                    < "$src"
            else
                mkdir -p "$dst_dir"
                cp -f "$src" "${dst}.new"
                chmod "$mode" "${dst}.new"
                mv -f "${dst}.new" "$dst"
            fi
            ;;
        ssh)
            ssh "${SSH_OPTS[@]}" "$SSH_TARGET" \
                "host-exec /system/bin/sh -c 'mkdir -p \"${dst_dir}\" && cat > \"${dst}.new\" && chmod ${mode} \"${dst}.new\" && mv -f \"${dst}.new\" \"${dst}\"'" \
                < "$src"
            ;;
        adb)
            tmp_remote="/data/local/tmp/sideveil_proxy_file_$$"
            adb -s "${ADB_SERIAL}" push "$src" "$tmp_remote" >/dev/null
            exec_remote "mkdir -p '${dst_dir}' && cp -f '${tmp_remote}' '${dst}.new' && chmod ${mode} '${dst}.new' && mv -f '${dst}.new' '${dst}' && rm -f '${tmp_remote}'"
            ;;
    esac
}

push_dir() {
    local src_dir="$1"
    local dst_dir="$2"
    local local_tar remote_tar
    case "$TRANSPORT" in
        local)
            if [ "$LOCAL_TRANSPORT" = "host-exec" ]; then
                tar -C "$src_dir" -cf - . \
                    | /usr/local/bin/host-exec /system/bin/sh -c \
                        "rm -rf '${dst_dir}' && mkdir -p '${dst_dir}' && tar -C '${dst_dir}' -xf -"
            else
                rm -rf "$dst_dir"
                mkdir -p "$dst_dir"
                cp -rf "${src_dir}"/. "${dst_dir}/"
            fi
            ;;
        ssh)
            tar -C "$src_dir" -cf - . \
                | ssh "${SSH_OPTS[@]}" "$SSH_TARGET" \
                    "host-exec /system/bin/sh -c 'rm -rf \"${dst_dir}\" && mkdir -p \"${dst_dir}\" && tar -C \"${dst_dir}\" -xf -'"
            ;;
        adb)
            local_tar="$(mktemp)"
            TMP_FILES+=("$local_tar")
            remote_tar="/data/local/tmp/sideveil_proxy_dir_$$.tar"
            tar -C "$src_dir" -cf "$local_tar" .
            adb -s "${ADB_SERIAL}" push "$local_tar" "$remote_tar" >/dev/null
            exec_remote "rm -rf '${dst_dir}' && mkdir -p '${dst_dir}' && tar -C '${dst_dir}' -xf '${remote_tar}' && rm -f '${remote_tar}'"
            rm -f "$local_tar"
            ;;
    esac
}

run_in_env() {
    if command -v mise >/dev/null 2>&1; then
        mise exec -- "$@"
    else
        "$@"
    fi
}

# 1. Local builds
if [ "$SKIP_BUILD" -eq 0 ]; then
    if [ "$DEPLOY_MODE" = "full" ] || [ "$DEPLOY_MODE" = "daemon" ]; then
        echo "[*] Building sideveil-proxy-daemon..."
        (
            cd "${ROOT_DIR}/daemon"
            run_in_env cargo build --release --target aarch64-linux-android -p sideveil-proxy-daemon
        )
        mkdir -p "${STAGE_OUT_DIR}/bin"
        cp "${ROOT_DIR}/daemon/target/aarch64-linux-android/release/sideveil-proxy-daemon" "${STAGE_OUT_DIR}/bin/sideveil-proxy-daemon"
        chmod 0755 "${STAGE_OUT_DIR}/bin/sideveil-proxy-daemon"
    fi

    if [ "$DEPLOY_MODE" = "full" ] && [ ! -f "${STAGE_OUT_DIR}/bin/mihomo" ]; then
        echo "[*] Preparing Mihomo binary..."
        "${SCRIPT_DIR}/fetch-mihomo.sh"
    fi

    if [ "$DEPLOY_MODE" = "full" ] || [ "$DEPLOY_MODE" = "webui" ]; then
        echo "[*] Building WebUI bundle..."
        (
            cd "${ROOT_DIR}/webui"
            run_in_env pnpm build
        )
    fi
fi

# 2. Deploy Module Metadata (full mode)
if [ "$DEPLOY_MODE" = "full" ]; then
    echo "[*] Deploying module metadata to ${REMOTE_MOD_DIR}..."
    push_file "${MODULE_DIR}/module.prop" "${REMOTE_MOD_DIR}/module.prop" 0644
    push_file "${MODULE_DIR}/customize.sh" "${REMOTE_MOD_DIR}/customize.sh" 0755
    push_file "${MODULE_DIR}/uninstall.sh" "${REMOTE_MOD_DIR}/uninstall.sh" 0755
fi

# 3. Deploy WebUI / Plugin
if [ "$DEPLOY_MODE" = "full" ] || [ "$DEPLOY_MODE" = "webui" ]; then
    echo "[*] Deploying plugin files to ${REMOTE_PLUGIN_DIR}..."
    PLUGIN_STAGE="$(mktemp -d)"
    chmod 0755 "${PLUGIN_STAGE}"
    TMP_FILES+=("${PLUGIN_STAGE}")
    cp "${MODULE_DIR}/plugin/manifest.json" "${PLUGIN_STAGE}/manifest.json"
    cp -r "${STAGE_OUT_DIR}/plugin/web" "${PLUGIN_STAGE}/web"
    push_dir "${PLUGIN_STAGE}" "${REMOTE_PLUGIN_DIR}"
    push_dir "${PLUGIN_STAGE}" "${REMOTE_MOD_DIR}/plugin"
    exec_remote "chown -R 0:1000 '${REMOTE_PLUGIN_DIR}' '${REMOTE_MOD_DIR}/plugin' && find '${REMOTE_PLUGIN_DIR}' '${REMOTE_MOD_DIR}/plugin' -type d -exec chmod 0755 {} + && find '${REMOTE_PLUGIN_DIR}' '${REMOTE_MOD_DIR}/plugin' -type f -exec chmod 0644 {} +"

    echo "[*] Triggering SideVeil plugin reload..."
    exec_remote "if [ -x /data/adb/modules/sideveil/bin/sideveil-ctl ]; then /data/adb/modules/sideveil/bin/sideveil-ctl plugins reload 2>/dev/null || true; /data/adb/modules/sideveil/bin/sideveil-ctl plugins grant sideveil.proxy --all-pending >/dev/null 2>&1 || true; else am force-stop pochita.sideveil.host 2>/dev/null || true; fi"

    if [ ! -f "${STAGE_OUT_DIR}/webroot/index.html" ]; then
        echo "[!] Error: Missing KernelSU WebUI build at ${STAGE_OUT_DIR}/webroot/index.html" >&2
        exit 1
    fi
    echo "[*] Deploying KernelSU WebUI to ${REMOTE_MOD_DIR}/webroot..."
    push_dir "${STAGE_OUT_DIR}/webroot" "${REMOTE_MOD_DIR}/webroot"
    exec_remote "chown -R 0:0 '${REMOTE_MOD_DIR}/webroot' && find '${REMOTE_MOD_DIR}/webroot' -type d -exec chmod 0755 {} + && find '${REMOTE_MOD_DIR}/webroot' -type f -exec chmod 0644 {} +"
fi

# 4. Deploy Daemon & Restart Supervisor
if [ "$DEPLOY_MODE" = "full" ] || [ "$DEPLOY_MODE" = "daemon" ]; then
    echo "[*] Deploying service.sh and sideveil-proxy-daemon to ${REMOTE_MOD_DIR}..."
    push_file "${MODULE_DIR}/service.sh" "${REMOTE_MOD_DIR}/service.sh" 0755
    push_file "${STAGE_OUT_DIR}/bin/sideveil-proxy-daemon" "${REMOTE_MOD_DIR}/bin/sideveil-proxy-daemon" 0755
    if [ "$DEPLOY_MODE" = "full" ] && [ -f "${STAGE_OUT_DIR}/bin/mihomo" ]; then
        echo "[*] Deploying Mihomo core to ${REMOTE_MOD_DIR}/bin/mihomo..."
        push_file "${STAGE_OUT_DIR}/bin/mihomo" "${REMOTE_MOD_DIR}/bin/mihomo" 0755
    fi
    if [ -d "${STAGE_OUT_DIR}/geodata" ] && [ -n "$(ls -A "${STAGE_OUT_DIR}/geodata" 2>/dev/null)" ]; then
        echo "[*] Deploying GeoData to ${REMOTE_MOD_DIR}/geodata..."
        push_dir "${STAGE_OUT_DIR}/geodata" "${REMOTE_MOD_DIR}/geodata"
        exec_remote "chown -R 0:0 '${REMOTE_MOD_DIR}/geodata' && chmod 0755 '${REMOTE_MOD_DIR}/geodata' && find '${REMOTE_MOD_DIR}/geodata' -type f -exec chmod 0644 {} +"
    fi

    echo "[*] Restarting SideVeil Proxy supervisor in root cgroup..."
    exec_remote "mkdir -p '${REMOTE_DATA_DIR}' && chown 0:0 '${REMOTE_DATA_DIR}' && chmod 0700 '${REMOTE_DATA_DIR}'"
    RESTART_CMD="$(cat <<EOF
OLD_PID="\$(pgrep -f 'sideveil-proxy-daemon --hub-socket' | head -n 1 2>/dev/null || true)"
for cg in /sys/fs/cgroup/cgroup.procs /dev/cpuctl/cgroup.procs /dev/cpuset/cgroup.procs; do
    [ -w "\$cg" ] && printf '%s\n' "\$\$" > "\$cg" 2>/dev/null || true
done
nohup /system/bin/sh "${REMOTE_MOD_DIR}/service.sh" --now >/dev/null 2>&1 </dev/null &
step=0
while [ "\$step" -lt 24 ]; do
    sleep 0.5
    CUR_PID="\$(pgrep -f 'sideveil-proxy-daemon --hub-socket' | head -n 1 2>/dev/null || true)"
    if [ -n "\$CUR_PID" ] && [ "\$CUR_PID" != "\$OLD_PID" ] \
        && [ -S /data/adb/sideveil/run/sideveil-proxy.sock ] \
        && "${REMOTE_MOD_DIR}/bin/sideveil-proxy-daemon" rpc proxy.getStatus --params '{}' >/dev/null 2>&1; then
        echo "[*] Daemon control socket ready (pid=\${CUR_PID})."
        exit 0
    fi
    step=\$((step + 1))
done
echo "[!] Error: sideveil-proxy.sock not ready within 12s." >&2
tail -n 30 /data/adb/sideveil/run/sideveil-proxy-daemon.log >&2 2>/dev/null || true
exit 1
EOF
)"
    exec_remote "${RESTART_CMD}"
fi

echo "[+] Hot-reload completed successfully."
