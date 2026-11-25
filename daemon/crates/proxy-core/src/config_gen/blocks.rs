//! Profile, sniffer, TUN, and provider path sanitization helpers for [`super`].

use serde_yaml_ng::{Mapping, Value};

use super::{
    DEFAULT_TUN_INET4_ADDRESS, DEFAULT_TUN_INET6_ADDRESS, DEFAULT_TUN_MTU, ProxySynthesisOptions,
    RuntimeConfigOptions, ykey, ystr, ystr_seq,
};
use crate::types::RoutingMode;

pub(super) fn apply_profile_block(root: &mut Mapping) {
    let profile_key = ykey("profile");
    let mut profile = root
        .get(&profile_key)
        .and_then(Value::as_mapping)
        .cloned()
        .unwrap_or_default();
    profile.insert(ykey("store-selected"), Value::Bool(true));
    profile.insert(ykey("store-fake-ip"), Value::Bool(true));
    root.insert(profile_key, Value::Mapping(profile));
}

pub(super) fn sanitize_all_provider_paths(root: &mut Mapping) {
    for section in ["proxy-providers", "rule-providers"] {
        let Some(Value::Mapping(providers)) = root.get_mut(ykey(section)) else {
            continue;
        };
        for (prov_key, prov_val) in providers.iter_mut() {
            let Some(prov_map) = prov_val.as_mapping_mut() else {
                continue;
            };
            let fallback_stem = prov_key
                .as_str()
                .map_or_else(|| "provider".to_owned(), sanitize_segment);
            let path_key = ykey("path");
            if let Some(raw_path) = prov_map.get(&path_key).and_then(Value::as_str) {
                let safe = sanitize_provider_rel_path(raw_path, &fallback_stem);
                prov_map.insert(path_key, ystr(&safe));
            }
        }
    }
}

fn sanitize_provider_rel_path(raw_path: &str, fallback_stem: &str) -> String {
    let mut segments: Vec<String> = raw_path
        .split(['/', '\\'])
        .map(str::trim)
        .filter(|seg| !seg.is_empty() && *seg != "." && *seg != "..")
        .map(sanitize_segment)
        .filter(|seg| !seg.is_empty())
        .collect();

    if segments.first().map(String::as_str) == Some("providers") {
        segments.remove(0);
    }
    if segments.is_empty() {
        let stem = if fallback_stem.is_empty() {
            "provider"
        } else {
            fallback_stem
        };
        return format!("./providers/{stem}.yaml");
    }
    format!("./providers/{}", segments.join("/"))
}

fn sanitize_segment(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('.');
    trimmed.to_owned()
}

pub(super) fn build_sniffer_block() -> Value {
    let mut sniffer = Mapping::new();
    sniffer.insert(ykey("enable"), Value::Bool(true));
    sniffer.insert(ykey("force-dns-mapping"), Value::Bool(true));
    sniffer.insert(ykey("parse-pure-ip"), Value::Bool(true));

    let mut protocols = Mapping::new();

    let mut tls = Mapping::new();
    tls.insert(
        ykey("ports"),
        Value::Sequence(vec![
            Value::Number(443u16.into()),
            Value::Number(8443u16.into()),
            Value::Number(5228u16.into()),
            Value::Number(5229u16.into()),
            Value::Number(5230u16.into()),
        ]),
    );
    tls.insert(ykey("override-destination"), Value::Bool(true));
    protocols.insert(ykey("TLS"), Value::Mapping(tls));

    let mut http = Mapping::new();
    http.insert(
        ykey("ports"),
        Value::Sequence(vec![Value::Number(80u16.into()), ystr("8080-8880")]),
    );
    http.insert(ykey("override-destination"), Value::Bool(true));
    protocols.insert(ykey("HTTP"), Value::Mapping(http));

    let mut quic = Mapping::new();
    quic.insert(
        ykey("ports"),
        Value::Sequence(vec![
            Value::Number(443u16.into()),
            Value::Number(8443u16.into()),
        ]),
    );
    quic.insert(ykey("override-destination"), Value::Bool(true));
    protocols.insert(ykey("QUIC"), Value::Mapping(quic));

    sniffer.insert(ykey("sniff"), Value::Mapping(protocols));
    sniffer.insert(
        ykey("skip-domain"),
        ystr_seq(&["Mijia Cloud", "+.push.apple.com"]),
    );
    Value::Mapping(sniffer)
}

pub(super) fn build_tun_block(
    opts: &RuntimeConfigOptions,
    synthesis: &ProxySynthesisOptions,
) -> Value {
    let mut tun = Mapping::new();
    tun.insert(
        ykey("enable"),
        Value::Bool(opts.routing_mode == RoutingMode::Tun),
    );
    tun.insert(ykey("device"), ystr(&opts.tun_device));
    tun.insert(ykey("stack"), ystr(&synthesis.tun_stack));
    tun.insert(ykey("mtu"), Value::Number(DEFAULT_TUN_MTU.into()));
    tun.insert(
        ykey("inet4-address"),
        ystr_seq(&[DEFAULT_TUN_INET4_ADDRESS]),
    );
    if synthesis.ipv6 {
        tun.insert(
            ykey("inet6-address"),
            ystr_seq(&[DEFAULT_TUN_INET6_ADDRESS]),
        );
    }
    tun.insert(ykey("auto-route"), Value::Bool(false));
    tun.insert(ykey("auto-detect-interface"), Value::Bool(true));
    tun.insert(ykey("strict-route"), Value::Bool(false));
    tun.insert(ykey("dns-hijack"), ystr_seq(&["any:53", "tcp://any:53"]));
    Value::Mapping(tun)
}
