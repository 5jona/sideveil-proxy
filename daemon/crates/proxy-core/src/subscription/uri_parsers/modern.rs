//! `Hysteria2`, `TUIC` v5, and `AnyTLS` URI parsers emitting ClashMeta (Mihomo) node mappings.

use serde_yaml_ng::{Mapping, Value};

use super::{
    apply_alpn_and_insecure, fallback_name, parse_query, split_fragment, split_host_port,
    split_query,
};
use crate::subscription::uri_decode::{percent_decode, ykey, ystr};

pub(in crate::subscription) fn parse_hysteria2_uri(rest: &str, seq: usize) -> Option<Mapping> {
    let (body, fragment) = split_fragment(rest);
    let (authority, query_str) = split_query(body);
    let (auth_raw, hostport) = authority.rsplit_once('@')?;
    let (host, port) = split_host_port(hostport)?;
    let password = percent_decode(auth_raw);
    if password.is_empty() || host.is_empty() {
        return None;
    }

    let q = parse_query(query_str);
    let name = fallback_name(fragment, "Hysteria2", seq);
    let mut node = Mapping::new();
    node.insert(ykey("name"), ystr(&name));
    node.insert(ykey("type"), ystr("hysteria2"));
    node.insert(ykey("server"), ystr(&host));
    node.insert(ykey("port"), Value::Number(port.into()));
    node.insert(ykey("password"), ystr(&password));

    if let Some(sni) = q.get("sni").filter(|s| !s.is_empty()) {
        node.insert(ykey("sni"), ystr(sni));
    }
    if let Some(obfs) = q.get("obfs").filter(|s| !s.is_empty()) {
        node.insert(ykey("obfs"), ystr(obfs));
    }
    if let Some(obfs_pw) = q.get("obfs-password").filter(|s| !s.is_empty()) {
        node.insert(ykey("obfs-password"), ystr(obfs_pw));
    }
    if let Some(ports) = q
        .get("mport")
        .or_else(|| q.get("ports"))
        .filter(|s| !s.is_empty())
    {
        node.insert(ykey("ports"), ystr(ports));
    }
    apply_alpn_and_insecure(&mut node, &q);
    Some(node)
}

pub(in crate::subscription) fn parse_tuic_uri(rest: &str, seq: usize) -> Option<Mapping> {
    let (body, fragment) = split_fragment(rest);
    let (authority, query_str) = split_query(body);
    let (userinfo_raw, hostport) = authority.rsplit_once('@')?;
    let (host, port) = split_host_port(hostport)?;
    if host.is_empty() {
        return None;
    }

    let q = parse_query(query_str);
    let decoded_userinfo = percent_decode(userinfo_raw);
    let (uuid, password) = match decoded_userinfo.split_once(':') {
        Some((u, p)) => (u.trim().to_owned(), p.to_owned()),
        None => (
            decoded_userinfo.trim().to_owned(),
            q.get("password").cloned().unwrap_or_default(),
        ),
    };
    if uuid.is_empty() {
        return None;
    }

    let name = fallback_name(fragment, "TUIC", seq);
    let mut node = Mapping::new();
    node.insert(ykey("name"), ystr(&name));
    node.insert(ykey("type"), ystr("tuic"));
    node.insert(ykey("server"), ystr(&host));
    node.insert(ykey("port"), Value::Number(port.into()));
    node.insert(ykey("uuid"), ystr(&uuid));
    node.insert(ykey("password"), ystr(&password));
    node.insert(ykey("udp"), Value::Bool(true));

    if let Some(sni) = q.get("sni").filter(|s| !s.is_empty()) {
        node.insert(ykey("sni"), ystr(sni));
    }
    if let Some(cc) = q
        .get("congestion_control")
        .or_else(|| q.get("congestion-control"))
        .filter(|s| !s.is_empty())
    {
        node.insert(ykey("congestion-control"), ystr(cc));
    }
    if let Some(relay_mode) = q
        .get("udp_relay_mode")
        .or_else(|| q.get("udp-relay-mode"))
        .filter(|s| !s.is_empty())
    {
        node.insert(ykey("udp-relay-mode"), ystr(relay_mode));
    }
    if let Some(reduce_rtt) = q
        .get("reduce_rtt")
        .or_else(|| q.get("reduce-rtt"))
        .or_else(|| q.get("zero_rtt_handshake"))
    {
        node.insert(ykey("reduce-rtt"), Value::Bool(parse_bool_flag(reduce_rtt)));
    }
    if let Some(disable_sni) = q.get("disable_sni").or_else(|| q.get("disable-sni")) {
        node.insert(
            ykey("disable-sni"),
            Value::Bool(parse_bool_flag(disable_sni)),
        );
    }
    apply_alpn_and_insecure(&mut node, &q);
    Some(node)
}

pub(in crate::subscription) fn parse_anytls_uri(rest: &str, seq: usize) -> Option<Mapping> {
    let (body, fragment) = split_fragment(rest);
    let (authority, query_str) = split_query(body);
    let (auth_raw, hostport) = authority.rsplit_once('@')?;
    let (host, port) = split_host_port(hostport)?;
    let password = percent_decode(auth_raw);
    if password.is_empty() || host.is_empty() {
        return None;
    }

    let q = parse_query(query_str);
    let name = fallback_name(fragment, "AnyTLS", seq);
    let mut node = Mapping::new();
    node.insert(ykey("name"), ystr(&name));
    node.insert(ykey("type"), ystr("anytls"));
    node.insert(ykey("server"), ystr(&host));
    node.insert(ykey("port"), Value::Number(port.into()));
    node.insert(ykey("password"), ystr(&password));
    let udp = q.get("udp").is_none_or(|v| parse_bool_flag(v));
    node.insert(ykey("udp"), Value::Bool(udp));

    if let Some(sni) = q
        .get("sni")
        .or_else(|| q.get("peer"))
        .filter(|s| !s.is_empty())
    {
        node.insert(ykey("sni"), ystr(sni));
    }
    if let Some(fp) = q
        .get("fp")
        .or_else(|| q.get("client-fingerprint"))
        .filter(|s| !s.is_empty())
    {
        node.insert(ykey("client-fingerprint"), ystr(fp));
    }
    if let Some(tfo) = q.get("tfo") {
        node.insert(ykey("tfo"), Value::Bool(parse_bool_flag(tfo)));
    }
    for (q_underscore, yaml_key) in [
        ("idle_session_check_interval", "idle-session-check-interval"),
        ("idle_session_timeout", "idle-session-timeout"),
        ("min_idle_session", "min-idle-session"),
    ] {
        if let Some(raw_num) = q.get(q_underscore).or_else(|| q.get(yaml_key))
            && let Ok(val) = raw_num.parse::<u64>()
        {
            node.insert(ykey(yaml_key), Value::Number(val.into()));
        }
    }
    apply_alpn_and_insecure(&mut node, &q);
    Some(node)
}

fn parse_bool_flag(raw: &str) -> bool {
    raw == "1" || raw.eq_ignore_ascii_case("true")
}
