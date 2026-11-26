#!/system/bin/sh
#
# Late-start service for SideVeil Proxy.
# Executed by KernelSU / Magisk after Android boot completion,
# or invoked with --now for immediate hot-reload supervision.
# Supervises sideveil-proxy-daemon with automatic restart, log rotation, and rollback.
#

for cg in /sys/fs/cgroup/cgroup.procs /dev/cpuctl/cgroup.procs /dev/cpuset/cgroup.procs; do
    [ -w "$cg" ] && printf '%s\n' "$$" > "$cg" 2>/dev/null || true
done

umask 077

MODDIR="${0%/*}"
LOG_TAG="SideVeilProxySvc"

PLUGIN_DIR="/data/system/sideveil/plugins/sideveil.proxy"
DATA_DIR="/data/system/sideveil/data/sideveil.proxy"
RUN_DIR="/data/system/sideveil/run"
ROOT_RUN_DIR="/data/adb/sideveil/run"
SUPERVISOR_PID_FILE="${ROOT_RUN_DIR}/sideveil-proxy-supervisor.pid"
DAEMON_LOG_FILE="${ROOT_RUN_DIR}/sideveil-proxy-daemon.log"
MAX_LOG_BYTES=524288
HUB_SOCKET="${RUN_DIR}/hub.sock"
CONTROL_SOCKET="${ROOT_RUN_DIR}/sideveil-proxy.sock"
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

rotate_log_if_needed() {
    if [ -f "$DAEMON_LOG_FILE" ]; then
        size="$(wc -c < "$DAEMON_LOG_FILE" 2>/dev/null | tr -d ' ' || printf '0')"
        case "$size" in
            ''|*[!0-9]*) size=0 ;;
        esac
        if [ "$size" -ge "$MAX_LOG_BYTES" ]; then
            mv -f "$DAEMON_LOG_FILE" "${DAEMON_LOG_FILE}.prev" 2>/dev/null || : > "$DAEMON_LOG_FILE"
        fi
    fi
    touch "$DAEMON_LOG_FILE" 2>/dev/null || true
    chmod 0600 "$DAEMON_LOG_FILE" 2>/dev/null || true
}

terminate_pid_gracefully() {
    target_pid="$1"
    case "$target_pid" in
        ''|*[!0-9]*) return 0 ;;
    esac
    if [ "$target_pid" = "$$" ]; then
        return 0
    fi
    if kill -0 "$target_pid" 2>/dev/null; then
        kill -TERM "$target_pid" 2>/dev/null || true
        step=0
        while [ "$step" -lt 25 ] && kill -0 "$target_pid" 2>/dev/null; do
            sleep 0.2
            step=$((step + 1))
        done
        kill -9 "$target_pid" 2>/dev/null || true
    fi
}

terminate_matching_processes() {
    pattern="$1"
    if command -v pgrep >/dev/null 2>&1; then
        for pid in $(pgrep -f "$pattern" 2>/dev/null || true); do
            terminate_pid_gracefully "$pid"
        done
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
    terminate_matching_processes "sideveil-proxy-daemon"
    # Only stop Mihomo processes launched from this module or its data directory
    terminate_matching_processes "$MIHOMO_BIN"
    terminate_matching_processes "$DATA_DIR"

    pkill -TERM -x "sideveil-proxy-" 2>/dev/null || true
    sleep 0.4
    pkill -KILL -x "sideveil-proxy-" 2>/dev/null || true
}

run_rollback() {
    if [ -x "$DAEMON_BIN" ]; then
        "$DAEMON_BIN" --rollback-only >>"$DAEMON_LOG_FILE" 2>&1 || true
    fi
}

cleanup_and_exit() {
    log_info "Signal received. Cleaning up processes..."
    stop_existing_processes
    run_rollback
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

compute_plugin_stamp() {
    src_root="$1"
    if command -v sha256sum >/dev/null 2>&1; then
        hash_cmd="sha256sum"
    elif command -v md5sum >/dev/null 2>&1; then
        hash_cmd="md5sum"
    else
        hash_cmd="cksum"
    fi
    {
        [ -f "${MODDIR}/module.prop" ] && "$hash_cmd" "${MODDIR}/module.prop" 2>/dev/null
        (
            cd "$src_root" 2>/dev/null && find . -type f | sort | while IFS= read -r rel; do
                "$hash_cmd" "$rel" 2>/dev/null
            done
        )
    } | "$hash_cmd" 2>/dev/null | awk '{print $1}'
}

sync_plugin_if_needed() {
    if [ ! -d "${MODDIR}/plugin" ]; then
        return 0
    fi
    stamp_file="${PLUGIN_DIR}/.sync-stamp"
    desired_stamp="$(compute_plugin_stamp "${MODDIR}/plugin" || true)"
    current_stamp="$(cat "$stamp_file" 2>/dev/null || true)"

    if [ ! -f "${PLUGIN_DIR}/manifest.json" ] \
        || [ ! -f "${PLUGIN_DIR}/web/index.html" ] \
        || [ -z "$desired_stamp" ] \
        || [ "$desired_stamp" != "$current_stamp" ]; then
        log_info "Syncing plugin bundle to ${PLUGIN_DIR} (stamp=${desired_stamp:-unknown})..."
        if [ -d "${MODDIR}/plugin/web" ]; then
            rm -rf "${PLUGIN_DIR}/web/assets"
            rm -rf "${PLUGIN_DIR}/web"
        fi
        cp -rf "${MODDIR}/plugin"/* "${PLUGIN_DIR}/"
        printf '%s\n' "$desired_stamp" > "$stamp_file"
        chown -R 0:1000 "$PLUGIN_DIR"
        find "$PLUGIN_DIR" -type d -exec chmod 0755 {} +
        find "$PLUGIN_DIR" -type f -exec chmod 0644 {} +
    fi
}

(umask 022 && mkdir -p "$PLUGIN_DIR" "$RUN_DIR")
mkdir -p "$DATA_DIR" "$ROOT_RUN_DIR"
chown 0:0 "$DATA_DIR" "$ROOT_RUN_DIR"
chmod 0700 "$DATA_DIR" "$ROOT_RUN_DIR"

sync_plugin_if_needed

if [ -x /data/adb/modules/sideveil/bin/sideveil-ctl ]; then
    /data/adb/modules/sideveil/bin/sideveil-ctl plugins grant sideveil.proxy --all-pending >/dev/null 2>&1 || true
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
chown 0:0 "$SUPERVISOR_PID_FILE" 2>/dev/null || true
chmod 0600 "$SUPERVISOR_PID_FILE" 2>/dev/null || true

stop_existing_processes

BACKOFF_SEC=2
DISABLED_HANDLED=0
while true; do
    if [ -f "${MODDIR}/remove" ]; then
        log_info "Module marked for removal. Stopping supervisor."
        stop_existing_processes
        run_rollback
        break
    fi

    if [ -f "${MODDIR}/disable" ]; then
        if [ "$DISABLED_HANDLED" -eq 0 ]; then
            log_info "Module marked as disabled. Halting proxy daemon."
            stop_existing_processes
            run_rollback
            DISABLED_HANDLED=1
        fi
        BACKOFF_SEC=2
        sleep 5
        continue
    fi
    DISABLED_HANDLED=0

    rotate_log_if_needed
    start_ts="$(date +%s 2>/dev/null || printf '0')"
    log_info "Launching sideveil-proxy-daemon..."
    "$DAEMON_BIN" \
        --hub-socket "$HUB_SOCKET" \
        --control-socket "$CONTROL_SOCKET" \
        --data-dir "$DATA_DIR" \
        --mihomo-bin "$MIHOMO_BIN" >>"$DAEMON_LOG_FILE" 2>&1 &
    DAEMON_PID=$!

    exit_code=0
    wait "$DAEMON_PID" || exit_code=$?
    DAEMON_PID=""

    end_ts="$(date +%s 2>/dev/null || printf '0')"
    uptime=$((end_ts - start_ts))
    if [ "$uptime" -ge 30 ]; then
        BACKOFF_SEC=2
    fi

    log_warn "sideveil-proxy-daemon exited (code=${exit_code}, uptime=${uptime}s); rolling back routing before restart in ${BACKOFF_SEC}s."
    run_rollback
    sleep "$BACKOFF_SEC"

    if [ "$BACKOFF_SEC" -lt 30 ]; then
        BACKOFF_SEC=$((BACKOFF_SEC * 2))
        if [ "$BACKOFF_SEC" -gt 30 ]; then
            BACKOFF_SEC=30
        fi
    fi
done

remove_supervisor_pid_file
