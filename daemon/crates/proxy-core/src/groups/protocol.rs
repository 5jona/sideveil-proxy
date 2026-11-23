//! Canonical protocol and strategy-group type normalization helpers for ClashMeta YAML parsing.

use std::collections::HashMap;

/// Resolves the canonical protocol or group type label for a member referenced by a strategy group.
pub(super) fn resolve_member_protocol(
    member: &str,
    protocol_map: &HashMap<String, String>,
    group_types: &HashMap<String, String>,
) -> String {
    if let Some(proto) = protocol_map.get(member) {
        return proto.clone();
    }
    if let Some(gtype) = group_types.get(member) {
        return gtype.clone();
    }
    match member.to_ascii_uppercase().as_str() {
        "DIRECT" => "Direct".to_owned(),
        "REJECT" | "REJECT-DROP" => "Reject".to_owned(),
        "PASS" => "Pass".to_owned(),
        _ => "Unknown".to_owned(),
    }
}

/// Normalizes a raw ClashMeta `proxy-groups[].type` string into its canonical display kind.
pub(super) fn canonical_group_type(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "select" | "selector" => "Selector".to_owned(),
        "url-test" | "urltest" => "URLTest".to_owned(),
        "fallback" => "Fallback".to_owned(),
        "load-balance" | "loadbalance" => "LoadBalance".to_owned(),
        "relay" => "Relay".to_owned(),
        other => other.to_owned(),
    }
}

/// Normalizes a raw ClashMeta `proxies[].type` string into its canonical protocol name.
pub(super) fn canonical_protocol(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ss" | "shadowsocks" => "Shadowsocks".to_owned(),
        "ssr" | "shadowsocksr" => "ShadowsocksR".to_owned(),
        "vless" => "VLESS".to_owned(),
        "vmess" => "VMess".to_owned(),
        "trojan" => "Trojan".to_owned(),
        "hysteria" => "Hysteria".to_owned(),
        "hysteria2" | "hy2" => "Hysteria2".to_owned(),
        "tuic" => "TUIC".to_owned(),
        "anytls" => "AnyTLS".to_owned(),
        "mieru" => "Mieru".to_owned(),
        "wireguard" => "WireGuard".to_owned(),
        "snell" => "Snell".to_owned(),
        "socks5" => "Socks5".to_owned(),
        "http" => "HTTP".to_owned(),
        "ssh" => "SSH".to_owned(),
        "direct" => "Direct".to_owned(),
        "reject" => "Reject".to_owned(),
        other => other.to_owned(),
    }
}
