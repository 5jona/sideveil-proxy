//! Per-protocol proxy URI parsers (`ss`, `vmess`, `vless`, `trojan`, `hysteria2`/`hy2`)
//! emitting ClashMeta (Mihomo) proxy node mappings.

use std::collections::HashMap;

use serde_yaml_ng::{Mapping, Value};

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

pub(super) fn parse_hysteria2_uri(rest: &str, seq: usize) -> Option<Mapping> {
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

fn apply_alpn_and_insecure(node: &mut Mapping, q: &HashMap<String, String>) {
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
        .or_else(|| q.get("insecure"))
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if insecure {
        node.insert(ykey("skip-cert-verify"), Value::Bool(true));
    }
}

fn apply_transport(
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

fn split_fragment(s: &str) -> (&str, Option<&str>) {
    match s.split_once('#') {
        Some((head, frag)) => (head, Some(frag)),
        None => (s, None),
    }
}

fn split_query(s: &str) -> (&str, &str) {
    match s.split_once('?') {
        Some((head, q)) => (head, q),
        None => (s, ""),
    }
}

fn parse_query(query: &str) -> HashMap<String, String> {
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

fn split_host_port(raw: &str) -> Option<(String, u16)> {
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

fn fallback_name(fragment: Option<&str>, prefix: &str, seq: usize) -> String {
    fragment
        .map(percent_decode)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{prefix}-{seq}"))
}

fn json_str(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn json_port(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<u16> {
    let v = obj.get(key)?;
    let port = v
        .as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u16>().ok()))?;
    (port > 0).then_some(port)
}
