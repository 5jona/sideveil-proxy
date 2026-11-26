//! Per-protocol proxy URI parsers (`ss`, `vmess`, `vless`, `trojan`, `hysteria2`, `tuic`, `anytls`)
//! emitting ClashMeta (Mihomo) proxy node mappings.

mod helpers;
mod modern;

use serde_yaml_ng::{Mapping, Value};

use self::helpers::{
    apply_alpn_and_insecure, apply_transport, fallback_name, json_port, json_str, parse_query,
    split_fragment, split_host_port, split_query,
};
pub(super) use self::modern::{parse_anytls_uri, parse_hysteria2_uri, parse_tuic_uri};
use super::uri_decode::{decode_base64_lenient, percent_decode, ykey, ystr};

pub(super) fn parse_ss_uri(rest: &str, seq: usize) -> Option<Mapping> {
    let (body, fragment) = split_fragment(rest);
    let (main_part, _query) = split_query(body);

    let (method, password, host, port) =
        if let Some((userinfo, hostport)) = main_part.rsplit_once('@') {
            let (host, port) = split_host_port(hostport)?;
            let decoded = decode_base64_lenient(userinfo)
                .and_then(|b| String::from_utf8(b).ok())
                .filter(|s| s.contains(':'))
                .unwrap_or_else(|| percent_decode(userinfo));
            let (method, password) = decoded.split_once(':')?;
            (method.to_owned(), password.to_owned(), host, port)
        } else {
            let decoded = String::from_utf8(decode_base64_lenient(main_part)?).ok()?;
            let (userinfo, hostport) = decoded.rsplit_once('@')?;
            let (method, password) = userinfo.split_once(':')?;
            let (host, port) = split_host_port(hostport)?;
            (method.to_owned(), password.to_owned(), host, port)
        };

    if method.is_empty() || host.is_empty() {
        return None;
    }

    let name = fallback_name(fragment, "SS", seq);
    let mut node = Mapping::new();
    node.insert(ykey("name"), ystr(&name));
    node.insert(ykey("type"), ystr("ss"));
    node.insert(ykey("server"), ystr(&host));
    node.insert(ykey("port"), Value::Number(port.into()));
    node.insert(ykey("cipher"), ystr(&method));
    node.insert(ykey("password"), ystr(&password));
    node.insert(ykey("udp"), Value::Bool(true));
    Some(node)
}

pub(super) fn parse_vmess_uri(rest: &str, seq: usize) -> Option<Mapping> {
    let bytes = decode_base64_lenient(rest.trim())?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let obj = json.as_object()?;

    let host = json_str(obj, "add")?;
    let port = json_port(obj, "port")?;
    let uuid = json_str(obj, "id")?;
    let alter_id = obj
        .get("aid")
        .and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .unwrap_or(0);
    let cipher = json_str(obj, "scy")
        .or_else(|| json_str(obj, "cipher"))
        .unwrap_or_else(|| "auto".to_owned());
    let name = json_str(obj, "ps").unwrap_or_else(|| format!("VMess-{seq}"));
    let tls = json_str(obj, "tls").is_some_and(|v| v.eq_ignore_ascii_case("tls") || v == "1");

    let mut node = Mapping::new();
    node.insert(ykey("name"), ystr(&name));
    node.insert(ykey("type"), ystr("vmess"));
    node.insert(ykey("server"), ystr(&host));
    node.insert(ykey("port"), Value::Number(port.into()));
    node.insert(ykey("uuid"), ystr(&uuid));
    node.insert(ykey("alterId"), Value::Number(alter_id.into()));
    node.insert(ykey("cipher"), ystr(&cipher));
    node.insert(ykey("udp"), Value::Bool(true));
    if tls {
        node.insert(ykey("tls"), Value::Bool(true));
        if let Some(sni) = json_str(obj, "sni").or_else(|| json_str(obj, "host")) {
            node.insert(ykey("servername"), ystr(&sni));
        }
        if let Some(fp) = json_str(obj, "fp") {
            node.insert(ykey("client-fingerprint"), ystr(&fp));
        }
    }
    if let Some(net) = json_str(obj, "net") {
        let host_hdr = json_str(obj, "host");
        let path = json_str(obj, "path");
        apply_transport(
            &mut node,
            &net,
            host_hdr.as_deref(),
            path.as_deref(),
            path.as_deref(),
        );
    }
    Some(node)
}

pub(super) fn parse_vless_uri(rest: &str, seq: usize) -> Option<Mapping> {
    let (body, fragment) = split_fragment(rest);
    let (authority, query_str) = split_query(body);
    let (uuid_raw, hostport) = authority.rsplit_once('@')?;
    let (host, port) = split_host_port(hostport)?;
    let uuid = percent_decode(uuid_raw);
    if uuid.is_empty() || host.is_empty() {
        return None;
    }

    let q = parse_query(query_str);
    let name = fallback_name(fragment, "VLESS", seq);
    let mut node = Mapping::new();
    node.insert(ykey("name"), ystr(&name));
    node.insert(ykey("type"), ystr("vless"));
    node.insert(ykey("server"), ystr(&host));
    node.insert(ykey("port"), Value::Number(port.into()));
    node.insert(ykey("uuid"), ystr(&uuid));
    node.insert(ykey("udp"), Value::Bool(true));

    let security = q.get("security").map_or("", String::as_str);
    if security.eq_ignore_ascii_case("tls") || security.eq_ignore_ascii_case("reality") {
        node.insert(ykey("tls"), Value::Bool(true));
    }
    if let Some(sni) = q.get("sni").filter(|s| !s.is_empty()) {
        node.insert(ykey("servername"), ystr(sni));
    }
    if let Some(fp) = q.get("fp").filter(|s| !s.is_empty()) {
        node.insert(ykey("client-fingerprint"), ystr(fp));
    }
    if let Some(flow) = q.get("flow").filter(|s| !s.is_empty()) {
        node.insert(ykey("flow"), ystr(flow));
    }
    if security.eq_ignore_ascii_case("reality")
        && let Some(pbk) = q.get("pbk").filter(|s| !s.is_empty())
    {
        let mut reality = Mapping::new();
        reality.insert(ykey("public-key"), ystr(pbk));
        if let Some(sid) = q.get("sid").filter(|s| !s.is_empty()) {
            reality.insert(ykey("short-id"), ystr(sid));
        }
        node.insert(ykey("reality-opts"), Value::Mapping(reality));
    }
    apply_alpn_and_insecure(&mut node, &q);
    if let Some(net) = q.get("type").filter(|s| !s.is_empty()) {
        apply_transport(
            &mut node,
            net,
            q.get("host").map(String::as_str),
            q.get("path").map(String::as_str),
            q.get("serviceName").map(String::as_str),
        );
    }
    Some(node)
}

pub(super) fn parse_trojan_uri(rest: &str, seq: usize) -> Option<Mapping> {
    let (body, fragment) = split_fragment(rest);
    let (authority, query_str) = split_query(body);
    let (pass_raw, hostport) = authority.rsplit_once('@')?;
    let (host, port) = split_host_port(hostport)?;
    let password = percent_decode(pass_raw);
    if password.is_empty() || host.is_empty() {
        return None;
    }

    let q = parse_query(query_str);
    let name = fallback_name(fragment, "Trojan", seq);
    let mut node = Mapping::new();
    node.insert(ykey("name"), ystr(&name));
    node.insert(ykey("type"), ystr("trojan"));
    node.insert(ykey("server"), ystr(&host));
    node.insert(ykey("port"), Value::Number(port.into()));
    node.insert(ykey("password"), ystr(&password));
    node.insert(ykey("udp"), Value::Bool(true));

    if let Some(sni) = q
        .get("sni")
        .or_else(|| q.get("peer"))
        .filter(|s| !s.is_empty())
    {
        node.insert(ykey("sni"), ystr(sni));
    }
    if let Some(fp) = q.get("fp").filter(|s| !s.is_empty()) {
        node.insert(ykey("client-fingerprint"), ystr(fp));
    }
    apply_alpn_and_insecure(&mut node, &q);
    if let Some(net) = q.get("type").filter(|s| !s.is_empty()) {
        apply_transport(
            &mut node,
            net,
            q.get("host").map(String::as_str),
            q.get("path").map(String::as_str),
            q.get("serviceName").map(String::as_str),
        );
    }
    Some(node)
}
