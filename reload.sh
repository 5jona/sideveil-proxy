#!/usr/bin/env bash
#
# Hot-reload development deployment script for SideVeil Proxy.
# Supports full, --webui-only, and --daemon-only deployments over SSH or locally on-device.
#

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MODULE_ID="sideveil_proxy"
REMOTE_MOD_DIR="/data/adb/modules/${MODULE_ID}"
REMOTE_PLUGIN_DIR="/data/system/sideveil/plugins/sideveil.proxy"
REMOTE_DATA_DIR="/data/system/sideveil/data/sideveil.proxy"

SKIP_BUILD=0
LOCAL_MODE=0
LOCAL_TRANSPORT=""
DEPLOY_MODE="full"
SSH_TARGET="${SSH_TARGET:-${STRATA_SSH_HOST:-}}"
SSH_PORT="${SSH_PORT:-${STRATA_SSH_PORT:-2222}}"

usage() {
    cat <<'EOF'
Usage: ./reload.sh [options] [ssh-target]

Options:
  --ssh <host|user@host>  Deploy and reload over Strata container SSH (host-exec)
  --ssh-port <port>       SSH port (default: 2222 or $STRATA_SSH_PORT)
  --local                 Deploy locally on-device (via host-exec or Android root)
  --skip-build            Skip local build/check steps
  --webui-only            Deploy only WebUI frontend and plugin manifest
  --daemon-only           Deploy only sideveil-proxy-daemon binary
  -h, --help              Show this help message
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --skip-build) SKIP_BUILD=1; shift ;;
        --local) LOCAL_MODE=1; SSH_TARGET=""; shift ;;
        --ssh) SSH_TARGET="$2"; shift 2 ;;
        --ssh-port) SSH_PORT="$2"; shift 2 ;;
        --webui-only) DEPLOY_MODE="webui"; shift ;;
        --daemon-only) DEPLOY_MODE="daemon"; shift ;;
        -h|--help) usage; exit 0 ;;
        *) SSH_TARGET="$1"; shift ;;
    esac
done

if [ "$LOCAL_MODE" -eq 0 ] && [ -z "$SSH_TARGET" ]; then
    if [ -x /usr/local/bin/host-exec ]; then
        LOCAL_MODE=1
        LOCAL_TRANSPORT="host-exec"
    elif [ -x /system/bin/getprop ] && [ "$(id -u)" -eq 0 ]; then
        LOCAL_MODE=1
        LOCAL_TRANSPORT="local"
    else
        echo "[!] Error: Specify --ssh <target> or run on-device with --local." >&2
        exit 1
    fi
elif [ "$LOCAL_MODE" -eq 1 ]; then
    if [ -x /usr/local/bin/host-exec ]; then
        LOCAL_TRANSPORT="host-exec"
    elif [ -x /system/bin/getprop ] && [ "$(id -u)" -eq 0 ]; then
        LOCAL_TRANSPORT="local"
    else
        echo "[!] Error: --local requires on-device host-exec or Android root." >&2
        exit 1
    fi
fi

if [ -n "$SSH_TARGET" ] && [[ "$SSH_TARGET" != *@* ]]; then
    SSH_TARGET="root@${SSH_TARGET}"
fi

SSH_OPTS=()
if [ "$LOCAL_MODE" -eq 0 ]; then
    SSH_CONTROL_DIR="${XDG_RUNTIME_DIR:-/tmp}/sideveil-proxy-ssh-$(id -u)"
    mkdir -p "${SSH_CONTROL_DIR}"
    chmod 0700 "${SSH_CONTROL_DIR}"
    SSH_OPTS=(
        -p "${SSH_PORT}"
        -o BatchMode=yes
        -o ConnectTimeout=6
        -o StrictHostKeyChecking=accept-new
        -o ControlMaster=auto
        -o ControlPersist=60
        -o "ControlPath=${SSH_CONTROL_DIR}/ctrl-%r@%h:%p"
    )
fi

exec_remote() {
    local cmd="$*"
    if [ "$LOCAL_MODE" -eq 1 ]; then
        if [ "$LOCAL_TRANSPORT" = "host-exec" ]; then
            printf '%s\n' "$cmd" | /usr/local/bin/host-exec /system/bin/sh -s
        else
            /system/bin/sh -c "$cmd"
        fi
    else
        printf '%s\n' "$cmd" | ssh "${SSH_OPTS[@]}" "$SSH_TARGET" "host-exec /system/bin/sh -s"
    fi
}

push_file() {
    local src="$1"
    local dst="$2"
    local mode="$3"
    local dst_dir
    dst_dir="$(dirname "$dst")"
    if [ "$LOCAL_MODE" -eq 1 ]; then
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
    else
        ssh "${SSH_OPTS[@]}" "$SSH_TARGET" \
            "host-exec /system/bin/sh -c 'mkdir -p \"${dst_dir}\" && cat > \"${dst}.new\" && chmod ${mode} \"${dst}.new\" && mv -f \"${dst}.new\" \"${dst}\"'" \
            < "$src"
    fi
}

push_dir() {
    local src_dir="$1"
    local dst_dir="$2"
    if [ "$LOCAL_MODE" -eq 1 ]; then
        if [ "$LOCAL_TRANSPORT" = "host-exec" ]; then
            tar -C "$src_dir" -cf - . \
                | /usr/local/bin/host-exec /system/bin/sh -c \
                    "rm -rf '${dst_dir}' && mkdir -p '${dst_dir}' && tar -C '${dst_dir}' -xf -"
        else
            rm -rf "$dst_dir"
            mkdir -p "$dst_dir"
            cp -rf "${src_dir}"/. "${dst_dir}/"
        fi
    else
        tar -C "$src_dir" -cf - . \
            | ssh "${SSH_OPTS[@]}" "$SSH_TARGET" \
                "host-exec /system/bin/sh -c 'rm -rf \"${dst_dir}\" && mkdir -p \"${dst_dir}\" && tar -C \"${dst_dir}\" -xf -'"
    fi
}

# 1. Local builds
if [ "$SKIP_BUILD" -eq 0 ]; then
    if [ "$DEPLOY_MODE" = "full" ] || [ "$DEPLOY_MODE" = "daemon" ]; then
        echo "[*] Building sideveil-proxy-daemon..."
        (
            cd "${SCRIPT_DIR}/daemon"
            cargo build --release --target aarch64-linux-android -p sideveil-proxy-daemon
        )
        mkdir -p "${SCRIPT_DIR}/bin"
        cp "${SCRIPT_DIR}/daemon/target/aarch64-linux-android/release/sideveil-proxy-daemon" "${SCRIPT_DIR}/bin/sideveil-proxy-daemon"
        chmod 0755 "${SCRIPT_DIR}/bin/sideveil-proxy-daemon"
    fi

    if [ "$DEPLOY_MODE" = "full" ] || [ "$DEPLOY_MODE" = "webui" ]; then
        echo "[*] Building WebUI bundle..."
        (
            cd "${SCRIPT_DIR}/webui"
            pnpm build
        )
    fi
fi

# 2. Deploy WebUI / Plugin
if [ "$DEPLOY_MODE" = "full" ] || [ "$DEPLOY_MODE" = "webui" ]; then
    echo "[*] Deploying plugin files to ${REMOTE_PLUGIN_DIR}..."
    push_dir "${SCRIPT_DIR}/plugin" "${REMOTE_PLUGIN_DIR}"
    push_dir "${SCRIPT_DIR}/plugin" "${REMOTE_MOD_DIR}/plugin"
    exec_remote "chown -R 0:1000 '${REMOTE_PLUGIN_DIR}' && find '${REMOTE_PLUGIN_DIR}' -type d -exec chmod 0755 {} + && find '${REMOTE_PLUGIN_DIR}' -type f -exec chmod 0644 {} +"

    echo "[*] Triggering SideVeil plugin reload..."
    exec_remote "if [ -x /data/adb/modules/sideveil/bin/sideveil-ctl ]; then /data/adb/modules/sideveil/bin/sideveil-ctl plugins reload 2>/dev/null || true; else am force-stop pochita.sideveil.host 2>/dev/null || true; fi"
fi

# 3. Deploy Daemon
if [ "$DEPLOY_MODE" = "full" ] || [ "$DEPLOY_MODE" = "daemon" ]; then
    echo "[*] Deploying sideveil-proxy-daemon to ${REMOTE_MOD_DIR}/bin/..."
    exec_remote "pkill -TERM -x sideveil-proxy- 2>/dev/null || true"
    sleep 0.3
    exec_remote "pkill -KILL -x sideveil-proxy- 2>/dev/null || true"

    push_file "${SCRIPT_DIR}/bin/sideveil-proxy-daemon" "${REMOTE_MOD_DIR}/bin/sideveil-proxy-daemon" 0755

    echo "[*] Restarting sideveil-proxy-daemon..."
    exec_remote "mkdir -p '${REMOTE_DATA_DIR}' && chown 0:0 '${REMOTE_DATA_DIR}' && chmod 0700 '${REMOTE_DATA_DIR}'"
    exec_remote "nohup '${REMOTE_MOD_DIR}/bin/sideveil-proxy-daemon' --hub-socket /data/system/sideveil/run/hub.sock --data-dir '${REMOTE_DATA_DIR}' --mihomo-bin '${REMOTE_MOD_DIR}/bin/mihomo' >/dev/null 2>&1 </dev/null &"
fi

echo "[+] Hot-reload completed successfully."
