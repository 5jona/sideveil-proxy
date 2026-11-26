#!/system/bin/sh
#
# Module uninstallation and network rollback script for SideVeil Proxy.
# Executed by KernelSU when the module is deleted.
#

MODDIR="${0%/*}"
DAEMON_BIN="${MODDIR}/bin/sideveil-proxy-daemon"
MIHOMO_BIN="${MODDIR}/bin/mihomo"
PLUGIN_DIR="/data/system/sideveil/plugins/sideveil.proxy"
DATA_DIR="/data/system/sideveil/data/sideveil.proxy"
SUPERVISOR_PID_FILE="/data/adb/sideveil/run/sideveil-proxy-supervisor.pid"
CONTROL_SOCKET_FILE="/data/adb/sideveil/run/sideveil-proxy.sock"

terminate_pid() {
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
        while [ "$step" -lt 10 ] && kill -0 "$target_pid" 2>/dev/null; do
            sleep 0.1
            step=$((step + 1))
        done
        kill -KILL "$target_pid" 2>/dev/null || true
    fi
}

terminate_matching() {
    pattern="$1"
    if command -v pgrep >/dev/null 2>&1; then
        for pid in $(pgrep -f "$pattern" 2>/dev/null || true); do
            terminate_pid "$pid"
        done
    fi
}

terminate_processes() {
    if [ -f "$SUPERVISOR_PID_FILE" ]; then
        sup_pid="$(cat "$SUPERVISOR_PID_FILE" 2>/dev/null || true)"
        terminate_pid "$sup_pid"
        rm -f "$SUPERVISOR_PID_FILE" 2>/dev/null || true
    fi

    terminate_matching "${MODDIR}/service.sh"
    terminate_matching "sideveil-proxy-daemon"
    terminate_matching "$MIHOMO_BIN"
    terminate_matching "$DATA_DIR"

    # Fallback for 15-char Linux task comm truncation ("sideveil-proxy-daemon" -> "sideveil-proxy-")
    pkill -TERM -x "sideveil-proxy-" 2>/dev/null || true
    sleep 0.3
    pkill -KILL -x "sideveil-proxy-" 2>/dev/null || true
}

resolve_ipt() {
    if [ -x /system/bin/iptables-legacy ]; then
        printf '%s' "/system/bin/iptables-legacy"
    elif [ -x /system/bin/iptables ]; then
        printf '%s' "/system/bin/iptables"
    else
        printf '%s' "iptables"
    fi
}

resolve_ip6t() {
    if [ -x /system/bin/ip6tables-legacy ]; then
        printf '%s' "/system/bin/ip6tables-legacy"
    elif [ -x /system/bin/ip6tables ]; then
        printf '%s' "/system/bin/ip6tables"
    else
        printf '%s' "ip6tables"
    fi
}

cleanup_chain() {
    bin="$1"
    table="$2"
    chain="$3"
    parent="$4"
    count=0
    while [ "$count" -lt 4 ] && "$bin" -w 5 -t "$table" -D "$parent" -j "$chain" 2>/dev/null; do
        count=$((count + 1))
    done
    "$bin" -w 5 -t "$table" -F "$chain" 2>/dev/null || true
    "$bin" -w 5 -t "$table" -X "$chain" 2>/dev/null || true
}

cleanup_ip_rules() {
    family="$1"
    for spec in \
        "fwmark 0x00400000/0x0ff00000 lookup 2024 pref 9000" \
        "fwmark 0x00400000/0x0ff00000 lookup 2024 pref 15000" \
        "fwmark 0x00400000/0x0ff00000 lookup 2024" \
        "fwmark 0x00400000/0xfff00000 lookup 2024 pref 9000" \
        "fwmark 0x00400000/0xfff00000 lookup 2024 pref 15000" \
        "fwmark 0x00400000/0xfff00000 lookup 2024" \
        "oif sideveil-tun0 lookup 2022" \
        "fwmark 0x2024/0x2024 lookup 2024" \
        "lookup 2024"; do
        count=0
        # shellcheck disable=SC2086
        while [ "$count" -lt 4 ] && ip $family rule del $spec 2>/dev/null; do
            count=$((count + 1))
        done
    done
    # shellcheck disable=SC2086
    ip $family route flush table 2024 2>/dev/null || true
}

terminate_processes

# Attempt graceful rollback through the daemon binary if available
if [ -x "$DAEMON_BIN" ]; then
    "$DAEMON_BIN" --rollback-only 2>/dev/null || true
fi

# Fallback direct teardown of iptables-legacy / ip6tables-legacy chains and policy rules
IPT_BIN="$(resolve_ipt)"
IP6T_BIN="$(resolve_ip6t)"

for bin in "$IPT_BIN" "$IP6T_BIN"; do
    cleanup_chain "$bin" mangle SIDEVEIL_PROXY_PRE PREROUTING
    cleanup_chain "$bin" mangle SIDEVEIL_PROXY_OUT OUTPUT
    cleanup_chain "$bin" filter SIDEVEIL_PROXY_FLT OUTPUT
    cleanup_chain "$bin" nat SIDEVEIL_PROXY_PRE PREROUTING
    cleanup_chain "$bin" nat SIDEVEIL_PROXY_OUT OUTPUT
done

cleanup_ip_rules ""
cleanup_ip_rules "-6"

# Remove plugin frontend, stale control socket, and manifest (preserve user configs in data/sideveil.proxy)
rm -f "$CONTROL_SOCKET_FILE"
rm -rf "$PLUGIN_DIR"
