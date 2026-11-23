#!/system/bin/sh
#
# Module uninstallation and network rollback script for SideVeil Proxy.
# Executed by KernelSU when the module is deleted.
#

MODDIR="${0%/*}"
DAEMON_BIN="${MODDIR}/bin/sideveil-proxy-daemon"
PLUGIN_DIR="/data/system/sideveil/plugins/sideveil.proxy"

terminate_processes() {
    pkill -TERM -x "sideveil-proxy-daemon" 2>/dev/null || true
    pkill -TERM -x "mihomo" 2>/dev/null || true
    sleep 0.4
    pkill -KILL -x "sideveil-proxy-daemon" 2>/dev/null || true
    pkill -KILL -x "mihomo" 2>/dev/null || true
}

cleanup_chain() {
    local table="$1"
    local chain="$2"
    local parent="$3"
    iptables -t "$table" -D "$parent" -j "$chain" 2>/dev/null || true
    iptables -t "$table" -F "$chain" 2>/dev/null || true
    iptables -t "$table" -X "$chain" 2>/dev/null || true
    ip6tables -t "$table" -D "$parent" -j "$chain" 2>/dev/null || true
    ip6tables -t "$table" -F "$chain" 2>/dev/null || true
    ip6tables -t "$table" -X "$chain" 2>/dev/null || true
}

terminate_processes

# Attempt graceful rollback through the daemon binary if available
if [ -x "$DAEMON_BIN" ]; then
    "$DAEMON_BIN" --rollback-only 2>/dev/null || true
fi

# Fallback direct teardown of iptables chains and ip rule entries
cleanup_chain nat SIDEVEIL_PROXY_PRE PREROUTING
cleanup_chain nat SIDEVEIL_PROXY_OUT OUTPUT
cleanup_chain mangle SIDEVEIL_PROXY_PRE PREROUTING
cleanup_chain mangle SIDEVEIL_PROXY_OUT OUTPUT

while ip rule del lookup 2024 2>/dev/null; do :; done
while ip -6 rule del lookup 2024 2>/dev/null; do :; done
while ip rule del fwmark 0x2024/0x2024 lookup 2024 2>/dev/null; do :; done
while ip -6 rule del fwmark 0x2024/0x2024 lookup 2024 2>/dev/null; do :; done

ip route flush table 2024 2>/dev/null || true
ip -6 route flush table 2024 2>/dev/null || true

# Remove plugin frontend and manifest (preserve user configs in data/sideveil.proxy)
rm -rf "$PLUGIN_DIR"
