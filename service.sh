#!/system/bin/sh
#
# Late-start service for SideVeil Proxy.
# Executed by KernelSU / Magisk after Android boot completion,
# or invoked with --now for immediate hot-reload supervision.
# Supervises sideveil-proxy-daemon with automatic restart and cleanup.
#

[ -w /sys/fs/cgroup/cgroup.procs ] && printf '%s\n' "$$" > /sys/fs/cgroup/cgroup.procs 2>/dev/null || true

MODDIR="${0%/*}"
LOG_TAG="SideVeilProxySvc"

PLUGIN_DIR="/data/system/sideveil/plugins/sideveil.proxy"
DATA_DIR="/data/system/sideveil/data/sideveil.proxy"
RUN_DIR="/data/system/sideveil/run"
ROOT_RUN_DIR="/data/adb/sideveil/run"
SUPERVISOR_PID_FILE="${ROOT_RUN_DIR}/sideveil-proxy-supervisor.pid"
HUB_SOCKET="${RUN_DIR}/hub.sock"
DAEMON_BIN="${MODDIR}/bin/sideveil-proxy-daemon"
MIHOMO_BIN="${MODDIR}/bin/mihomo"
DAEMON_PID=""
SKIP_BOOT_WAIT=0

for arg in "$@"; do
    case "$arg" in
        --now) SKIP_BOOT_WAIT=1 ;;
    esac
done

log_info() {
    log -t "$LOG_TAG" -p i "$1"
}

log_warn() {
    log -t "$LOG_TAG" -p w "$1"
}

terminate_pid_gracefully() {
    target_pid="$1"
    case "$target_pid" in
        ''|*[!0-9]*) return 0 ;;
    esac
    if kill -0 "$target_pid" 2>/dev/null; then
        kill -TERM "$target_pid" 2>/dev/null || true
        step=0
        while [ "$step" -lt 10 ] && kill -0 "$target_pid" 2>/dev/null; do
            sleep 0.2
            step=$((step + 1))
        done
        kill -9 "$target_pid" 2>/dev/null || true
    fi
}

remove_supervisor_pid_file() {
    if [ -f "$SUPERVISOR_PID_FILE" ]; then
        recorded_pid="$(cat "$SUPERVISOR_PID_FILE" 2>/dev/null || true)"
        if [ "$recorded_pid" = "$$" ]; then
            rm -f "$SUPERVISOR_PID_FILE" 2>/dev/null || true
        fi
    fi
}

stop_existing_processes() {
    if [ -n "$DAEMON_PID" ]; then
        terminate_pid_gracefully "$DAEMON_PID"
        DAEMON_PID=""
    fi
    pkill -TERM -x "sideveil-proxy-daemon" 2>/dev/null || true
    pkill -TERM -x "sideveil-proxy-" 2>/dev/null || true
    pkill -TERM -x "mihomo" 2>/dev/null || true
    sleep 0.4
    pkill -KILL -x "sideveil-proxy-daemon" 2>/dev/null || true
    pkill -KILL -x "sideveil-proxy-" 2>/dev/null || true
    pkill -KILL -x "mihomo" 2>/dev/null || true
}

cleanup_and_exit() {
    log_info "Signal received. Cleaning up processes..."
    stop_existing_processes
    if [ -x "$DAEMON_BIN" ]; then
        "$DAEMON_BIN" --rollback-only 2>/dev/null || true
    fi
    remove_supervisor_pid_file
    exit 0
}

trap cleanup_and_exit TERM INT

if [ "$SKIP_BOOT_WAIT" -eq 0 ]; then
    until [ "$(getprop sys.boot_completed)" = "1" ]; do
        sleep 2
    done
    log_info "Boot completed. Initializing SideVeil Proxy supervisor..."
else
    log_info "Immediate start requested (--now). Initializing SideVeil Proxy supervisor..."
fi

mkdir -p "$PLUGIN_DIR" "$DATA_DIR" "$RUN_DIR" "$ROOT_RUN_DIR"
chown 0:0 "$DATA_DIR"
chmod 0700 "$DATA_DIR"

if [ ! -f "${PLUGIN_DIR}/manifest.json" ] && [ -d "${MODDIR}/plugin" ]; then
    log_info "Syncing missing plugin files to ${PLUGIN_DIR}..."
    cp -rf "${MODDIR}/plugin"/* "${PLUGIN_DIR}/"
    chown -R 0:1000 "$PLUGIN_DIR"
    find "$PLUGIN_DIR" -type d -exec chmod 0755 {} +
    find "$PLUGIN_DIR" -type f -exec chmod 0644 {} +
fi

if [ ! -x "$DAEMON_BIN" ]; then
    log_warn "Error: $DAEMON_BIN not found or not executable. Exiting."
    exit 1
fi

if [ -f "$SUPERVISOR_PID_FILE" ]; then
    old_supervisor_pid="$(cat "$SUPERVISOR_PID_FILE" 2>/dev/null || true)"
    if [ -n "$old_supervisor_pid" ] && [ "$old_supervisor_pid" != "$$" ]; then
        log_info "Stopping previous supervisor (PID ${old_supervisor_pid})..."
        terminate_pid_gracefully "$old_supervisor_pid"
    fi
fi
printf '%s\n' "$$" > "$SUPERVISOR_PID_FILE"

stop_existing_processes

while true; do
    if [ -f "${MODDIR}/remove" ]; then
        log_info "Module marked for removal. Stopping supervisor."
        stop_existing_processes
        if [ -x "$DAEMON_BIN" ]; then
            "$DAEMON_BIN" --rollback-only 2>/dev/null || true
        fi
        break
    fi

    if [ -f "${MODDIR}/disable" ]; then
        log_info "Module marked as disabled. Halting proxy daemon."
        stop_existing_processes
        if [ -x "$DAEMON_BIN" ]; then
            "$DAEMON_BIN" --rollback-only 2>/dev/null || true
        fi
        sleep 5
        continue
    fi

    log_info "Launching sideveil-proxy-daemon..."
    "$DAEMON_BIN" \
        --hub-socket "$HUB_SOCKET" \
        --data-dir "$DATA_DIR" \
        --mihomo-bin "$MIHOMO_BIN" >/dev/null 2>&1 &
    DAEMON_PID=$!

    wait "$DAEMON_PID" || true
    DAEMON_PID=""
    sleep 2
done

remove_supervisor_pid_file
