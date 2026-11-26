//! Shared query, transport, authority, and JSON extraction helpers for proxy URI parsers.

use std::collections::HashMap;

use serde_yaml_ng::{Mapping, Value};

use super::super::uri_decode::{percent_decode, ykey, ystr};

pub(super) fn apply_alpn_and_insecure(node: &mut Mapping, q: &HashMap<String, String>) {
    if let Some(alpn) = q.get("alpn").filter(|s| !s.is_empty()) {
        let items: Vec<Value> = alpn
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ystr)
            .collect();
        if !items.is_empty() {
            node.insert(ykey("alpn"), Value::Sequence(items));
        }
    }
    let insecure = q
        .get("allowInsecure")
        .or_else(|| q.get("allow_insecure"))
        .or_else(|| q.get("insecure"))
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if insecure {
        node.insert(ykey("skip-cert-verify"), Value::Bool(true));
    }
}

pub(super) fn apply_transport(
    node: &mut Mapping,
    network: &str,
    host: Option<&str>,
    path: Option<&str>,
    service_name: Option<&str>,
) {
    match network.to_ascii_lowercase().as_str() {
        "ws" => {
            node.insert(ykey("network"), ystr("ws"));
            let mut ws = Mapping::new();
            if let Some(p) = path.filter(|s| !s.is_empty()) {
                ws.insert(ykey("path"), ystr(p));
            }
            if let Some(h) = host.filter(|s| !s.is_empty()) {
                let mut headers = Mapping::new();
                headers.insert(ykey("Host"), ystr(h));
                ws.insert(ykey("headers"), Value::Mapping(headers));
            }
            if !ws.is_empty() {
                node.insert(ykey("ws-opts"), Value::Mapping(ws));
            }
        }
        "grpc" => {
            node.insert(ykey("network"), ystr("grpc"));
            if let Some(svc) = service_name.or(path).filter(|s| !s.is_empty()) {
                let mut grpc = Mapping::new();
                grpc.insert(ykey("grpc-service-name"), ystr(svc));
                node.insert(ykey("grpc-opts"), Value::Mapping(grpc));
            }
        }
        "h2" | "http" => {
            node.insert(ykey("network"), ystr("h2"));
            let mut h2 = Mapping::new();
            if let Some(p) = path.filter(|s| !s.is_empty()) {
                h2.insert(ykey("path"), ystr(p));
            }
            if let Some(h) = host.filter(|s| !s.is_empty()) {
                h2.insert(ykey("host"), Value::Sequence(vec![ystr(h)]));
            }
            if !h2.is_empty() {
                node.insert(ykey("h2-opts"), Value::Mapping(h2));
            }
        }
        _ => {}
    }
}

pub(super) fn split_fragment(s: &str) -> (&str, Option<&str>) {
    match s.split_once('#') {
        Some((head, frag)) => (head, Some(frag)),
        None => (s, None),
    }
}

pub(super) fn split_query(s: &str) -> (&str, &str) {
    match s.split_once('?') {
        Some((head, q)) => (head, q),
        None => (s, ""),
    }
}

pub(super) fn parse_query(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let key = percent_decode(k.trim());
            if !key.is_empty() {
                map.insert(key, percent_decode(v.trim()));
            }
        }
    }
    map
}

pub(super) fn split_host_port(raw: &str) -> Option<(String, u16)> {
    let trimmed = raw.trim().trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port_str = after.strip_prefix(':')?;
        let port = port_str.parse::<u16>().ok()?;
        return (!host.is_empty() && port > 0).then(|| (host.to_owned(), port));
    }
    let (host, port_str) = trimmed.rsplit_once(':')?;
    let port = port_str.parse::<u16>().ok()?;
    (!host.is_empty() && port > 0).then(|| (host.to_owned(), port))
}

pub(super) fn fallback_name(fragment: Option<&str>, prefix: &str, seq: usize) -> String {
    fragment
        .map(percent_decode)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{prefix}-{seq}"))
}

pub(super) fn json_str(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<String> {
    obj.get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(super) fn json_port(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<u16> {
    let v = obj.get(key)?;
    let port = v
        .as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u16>().ok()))?;
    (port > 0).then_some(port)
}
