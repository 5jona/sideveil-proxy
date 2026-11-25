//! Base64 and plain proxy-URI list decoding into ClashMeta (Mihomo) YAML subscriptions.

use std::collections::HashSet;

use serde_yaml_ng::{Mapping, Value};

use super::uri_parsers::{
    parse_anytls_uri, parse_hysteria2_uri, parse_ss_uri, parse_trojan_uri, parse_tuic_uri,
    parse_vless_uri, parse_vmess_uri,
};

const KNOWN_SCHEMES: &[&str] = &[
    "ss://",
    "vmess://",
    "vless://",
    "trojan://",
    "hysteria2://",
    "hy2://",
    "tuic://",
    "anytls://",
];

/// Attempts to decode a raw Base64-encoded or newline-delimited proxy URI list into
/// valid ClashMeta (Mihomo) YAML containing `proxies`, `proxy-groups`, and `rules`.
///
/// Returns `None` if `raw` does not contain any recognizable supported proxy URIs.
pub(crate) fn try_decode_uri_subscription(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() {
        return None;
    }

    let decoded_storage: String;
    let text = if contains_known_uri_line(trimmed) {
        trimmed
    } else {
        let bytes = decode_base64_lenient(trimmed)?;
        decoded_storage = String::from_utf8(bytes).ok()?;
        let inner = decoded_storage.trim().trim_start_matches('\u{feff}');
        if !contains_known_uri_line(inner) {
            return None;
        }
        inner
    };

    let mut used_names = HashSet::new();
    let mut proxies: Vec<Value> = Vec::new();
    let mut proxy_names: Vec<String> = Vec::new();

    for (idx, line) in text.lines().enumerate() {
        let uri = line.trim();
        if uri.is_empty() || uri.starts_with('#') {
            continue;
        }
        let Some(mut node) = parse_single_uri(uri, idx + 1) else {
            continue;
        };
        let raw_name = node
            .get(ykey("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Node")
            .to_owned();
        let unique_name = deduplicate_name(&raw_name, &mut used_names);
        node.insert(ykey("name"), ystr(&unique_name));
        proxy_names.push(unique_name);
        proxies.push(Value::Mapping(node));
    }

    if proxies.is_empty() {
        return None;
    }

    build_clash_yaml_from_nodes(proxies, &proxy_names)
}

fn contains_known_uri_line(text: &str) -> bool {
    text.lines().any(|line| {
        let l = line.trim();
        KNOWN_SCHEMES
            .iter()
            .any(|scheme| l.len() > scheme.len() && l[..scheme.len()].eq_ignore_ascii_case(scheme))
    })
}

fn parse_single_uri(uri: &str, seq: usize) -> Option<Mapping> {
    let lower_prefix: String = uri
        .chars()
        .take(12)
        .collect::<String>()
        .to_ascii_lowercase();
    if lower_prefix.starts_with("ss://") {
        parse_ss_uri(&uri[5..], seq)
    } else if lower_prefix.starts_with("vmess://") {
        parse_vmess_uri(&uri[8..], seq)
    } else if lower_prefix.starts_with("vless://") {
        parse_vless_uri(&uri[8..], seq)
    } else if lower_prefix.starts_with("trojan://") {
        parse_trojan_uri(&uri[9..], seq)
    } else if lower_prefix.starts_with("hysteria2://") {
        parse_hysteria2_uri(&uri[12..], seq)
    } else if lower_prefix.starts_with("hy2://") {
        parse_hysteria2_uri(&uri[6..], seq)
    } else if lower_prefix.starts_with("tuic://") {
        parse_tuic_uri(&uri[7..], seq)
    } else if lower_prefix.starts_with("anytls://") {
        parse_anytls_uri(&uri[9..], seq)
    } else {
        None
    }
}

fn deduplicate_name(base: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_owned()) {
        return base.to_owned();
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base} #{n}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        n += 1;
    }
}

fn build_clash_yaml_from_nodes(proxies: Vec<Value>, proxy_names: &[String]) -> Option<String> {
    let mut root = Mapping::new();
    root.insert(ykey("proxies"), Value::Sequence(proxies));

    let mut proxy_group_members: Vec<Value> = Vec::with_capacity(proxy_names.len() + 2);
    proxy_group_members.push(ystr("Auto"));
    for name in proxy_names {
        proxy_group_members.push(ystr(name));
    }
    proxy_group_members.push(ystr("DIRECT"));

    let mut select_group = Mapping::new();
    select_group.insert(ykey("name"), ystr("PROXY"));
    select_group.insert(ykey("type"), ystr("select"));
    select_group.insert(ykey("proxies"), Value::Sequence(proxy_group_members));

    let mut auto_group = Mapping::new();
    auto_group.insert(ykey("name"), ystr("Auto"));
    auto_group.insert(ykey("type"), ystr("url-test"));
    auto_group.insert(ykey("url"), ystr("http://www.gstatic.com/generate_204"));
    auto_group.insert(ykey("interval"), Value::Number(300u16.into()));
    auto_group.insert(
        ykey("proxies"),
        Value::Sequence(proxy_names.iter().map(|n| ystr(n)).collect()),
    );

    root.insert(
        ykey("proxy-groups"),
        Value::Sequence(vec![
            Value::Mapping(select_group),
            Value::Mapping(auto_group),
        ]),
    );
    root.insert(
        ykey("rules"),
        Value::Sequence(vec![
            ystr("GEOIP,PRIVATE,DIRECT,no-resolve"),
            ystr("GEOIP,CN,DIRECT,no-resolve"),
            ystr("MATCH,PROXY"),
        ]),
    );

    serde_yaml_ng::to_string(&Value::Mapping(root)).ok()
}

pub(super) fn ykey(k: &str) -> Value {
    Value::String(k.to_owned())
}

pub(super) fn ystr(s: &str) -> Value {
    Value::String(s.to_owned())
}

/// Decodes RFC 4648 standard or URL-safe Base64, ignoring ASCII whitespace and optional `=` padding.
pub(super) fn decode_base64_lenient(input: &str) -> Option<Vec<u8>> {
    let mut vals: Vec<u8> = Vec::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_whitespace() || b == b'=' {
            continue;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        vals.push(v);
    }
    if vals.len() < 2 || vals.len() % 4 == 1 {
        return None;
    }

    let mut out = Vec::with_capacity((vals.len() * 3) / 4);
    let (chunks, rem) = vals.as_chunks::<4>();
    for c in chunks {
        out.push((c[0] << 2) | (c[1] >> 4));
        out.push((c[1] << 4) | (c[2] >> 2));
        out.push((c[2] << 6) | c[3]);
    }
    match rem.len() {
        2 => out.push((rem[0] << 2) | (rem[1] >> 4)),
        3 => {
            out.push((rem[0] << 2) | (rem[1] >> 4));
            out.push((rem[1] << 4) | (rem[2] >> 2));
        }
        _ => {}
    }
    Some(out)
}

/// Percent-decodes UTF-8 URI fragments, usernames, and query values.
pub(super) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
