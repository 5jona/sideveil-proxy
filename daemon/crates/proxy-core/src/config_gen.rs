//! Safe runtime `ClashMeta` (Mihomo) configuration synthesizer.
//!
//! Preserves subscription `proxies`, `proxy-groups`, `proxy-providers`, `rule-providers`,
//! and `rules` while enforcing `SideVeil` security and Android routing invariants.

use serde_yaml_ng::{Mapping, Value};

use crate::subscription::{SubscriptionError, parse_clash_yaml};
use crate::types::{ProxyMode, RoutingMode};

/// Errors returned while synthesizing a hardened Mihomo runtime configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigGenError {
    /// Input subscription YAML failed validation.
    #[error("subscription validation failed: {0}")]
    Subscription(#[from] SubscriptionError),

    /// YAML serialization or deserialization failed.
    #[error("YAML processing failed: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),
}

/// Runtime parameters injected into a synthesized Mihomo configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfigOptions {
    /// Local loopback HTTP/SOCKS5 mixed listener port.
    pub mixed_port: u16,
    /// Loopback External Controller bind address (e.g. `127.0.0.1:19090`).
    pub controller_addr: String,
    /// Ephemeral bearer secret protecting the External Controller API.
    pub controller_secret: String,
    /// Active ClashMeta traffic routing mode (`rule`, `global`, or `direct`).
    pub proxy_mode: ProxyMode,
    /// Android traffic capture mode (`tun` or `local`).
    pub routing_mode: RoutingMode,
    /// Name of the Android TUN network interface (e.g. `sideveil0`).
    pub tun_device: String,
    /// Linux fwmark applied to Mihomo outbound sockets to bypass TUN policy routing.
    pub routing_mark: u32,
}

fn ykey(k: &str) -> Value {
    Value::String(k.to_owned())
}

fn ystr(s: &str) -> Value {
    Value::String(s.to_owned())
}

fn ystr_seq(items: &[&str]) -> Value {
    Value::Sequence(items.iter().map(|s| ystr(s)).collect())
}

/// Synthesizes a hardened Mihomo runtime YAML configuration from a raw subscription YAML.
pub fn synthesize_mihomo_config(
    raw_yaml: &str,
    opts: &RuntimeConfigOptions,
) -> Result<String, ConfigGenError> {
    parse_clash_yaml(raw_yaml)?;

    let parsed: Value = serde_yaml_ng::from_str(raw_yaml)?;
    let Value::Mapping(mut root) = parsed else {
        return Err(ConfigGenError::Subscription(
            SubscriptionError::TopLevelNotMapping,
        ));
    };

    root.insert(ykey("mixed-port"), Value::Number(opts.mixed_port.into()));
    root.insert(ykey("allow-lan"), Value::Bool(false));
    root.insert(ykey("bind-address"), ystr("127.0.0.1"));
    root.insert(ykey("mode"), ystr(opts.proxy_mode.as_mihomo_str()));
    root.insert(ykey("log-level"), ystr("warning"));
    root.insert(ykey("external-controller"), ystr(&opts.controller_addr));
    root.insert(ykey("secret"), ystr(&opts.controller_secret));
    root.insert(ykey("ipv6"), Value::Bool(true));
    root.insert(ykey("unified-delay"), Value::Bool(true));
    root.insert(ykey("tcp-concurrent"), Value::Bool(true));
    root.insert(ykey("find-process-mode"), ystr("off"));

    if opts.routing_mode == RoutingMode::Tun {
        root.insert(
            ykey("routing-mark"),
            Value::Number(opts.routing_mark.into()),
        );
    } else {
        root.remove(ykey("routing-mark"));
    }

    root.insert(ykey("tun"), build_tun_block(opts));
    apply_dns_block(&mut root);

    let out = serde_yaml_ng::to_string(&Value::Mapping(root))?;
    Ok(out)
}

fn build_tun_block(opts: &RuntimeConfigOptions) -> Value {
    let mut tun = Mapping::new();
    tun.insert(
        ykey("enable"),
        Value::Bool(opts.routing_mode == RoutingMode::Tun),
    );
    tun.insert(ykey("device"), ystr(&opts.tun_device));
    tun.insert(ykey("stack"), ystr("gvisor"));
    tun.insert(ykey("auto-route"), Value::Bool(false));
    tun.insert(ykey("auto-detect-interface"), Value::Bool(true));
    tun.insert(ykey("strict-route"), Value::Bool(false));
    tun.insert(ykey("dns-hijack"), ystr_seq(&["any:53", "tcp://any:53"]));
    Value::Mapping(tun)
}

const DEFAULT_PLAIN_NAMESERVERS: &[&str] = &["223.5.5.5", "119.29.29.29"];

fn sanitize_default_nameserver(dns: &mut Mapping) {
    let key = ykey("default-nameserver");
    match dns.get_mut(&key) {
        Some(Value::Sequence(seq)) => {
            seq.retain(|entry| {
                !entry
                    .as_str()
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case("system"))
            });
            if seq.is_empty() {
                *seq = DEFAULT_PLAIN_NAMESERVERS.iter().map(|s| ystr(s)).collect();
            }
        }
        Some(Value::String(s)) if s.trim().eq_ignore_ascii_case("system") => {
            dns.insert(key, ystr_seq(DEFAULT_PLAIN_NAMESERVERS));
        }
        None => {
            dns.insert(key, ystr_seq(DEFAULT_PLAIN_NAMESERVERS));
        }
        _ => {}
    }
}

fn apply_dns_block(root: &mut Mapping) {
    let dns_key = ykey("dns");
    let has_enabled_dns = root
        .get(&dns_key)
        .and_then(Value::as_mapping)
        .and_then(|m| m.get(ykey("enable")))
        .and_then(Value::as_bool)
        == Some(true);

    if has_enabled_dns && let Some(Value::Mapping(existing_dns)) = root.get_mut(&dns_key) {
        existing_dns.insert(ykey("enable"), Value::Bool(true));
        existing_dns.insert(ykey("listen"), ystr("127.0.0.1:1053"));
        existing_dns.insert(ykey("ipv6"), Value::Bool(true));
        sanitize_default_nameserver(existing_dns);
        // Preserve subscription-defined `nameserver-policy` for proxy server hostnames;
        // only inject `proxy-server-nameserver` if the subscription defines neither.
        if !existing_dns.contains_key(ykey("proxy-server-nameserver"))
            && !existing_dns.contains_key(ykey("nameserver-policy"))
        {
            existing_dns.insert(
                ykey("proxy-server-nameserver"),
                ystr_seq(DEFAULT_PLAIN_NAMESERVERS),
            );
        }
        return;
    }

    let mut dns = Mapping::new();
    dns.insert(ykey("enable"), Value::Bool(true));
    dns.insert(ykey("listen"), ystr("127.0.0.1:1053"));
    dns.insert(ykey("ipv6"), Value::Bool(true));
    dns.insert(ykey("enhanced-mode"), ystr("fake-ip"));
    dns.insert(ykey("fake-ip-range"), ystr("198.18.0.1/16"));
    dns.insert(
        ykey("default-nameserver"),
        ystr_seq(DEFAULT_PLAIN_NAMESERVERS),
    );
    dns.insert(
        ykey("proxy-server-nameserver"),
        ystr_seq(DEFAULT_PLAIN_NAMESERVERS),
    );
    dns.insert(ykey("nameserver"), ystr_seq(DEFAULT_PLAIN_NAMESERVERS));
    dns.insert(
        ykey("fallback"),
        ystr_seq(&["https://1.1.1.1/dns-query", "https://8.8.8.8/dns-query"]),
    );
    let mut fallback_filter = Mapping::new();
    fallback_filter.insert(ykey("geoip"), Value::Bool(true));
    fallback_filter.insert(ykey("geoip-code"), ystr("CN"));
    fallback_filter.insert(ykey("ipcidr"), ystr_seq(&["240.0.0.0/4", "0.0.0.0/32"]));
    dns.insert(ykey("fallback-filter"), Value::Mapping(fallback_filter));
    root.insert(dns_key, Value::Mapping(dns));
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE_SUB_YAML: &str = r#"
mixed-port: 1080
allow-lan: true
bind-address: "*"
ipv6: true
proxies:
  - name: "Alpha-VLESS"
    type: vless
    server: node-alpha.example.invalid
    port: 443
    uuid: "00000000-0000-0000-0000-000000000001"
proxy-groups:
  - name: "PROXY"
    type: select
    proxies:
      - "Alpha-VLESS"
rules:
  - DOMAIN-SUFFIX,example.invalid,PROXY
  - MATCH,DIRECT
"#;

    fn sample_opts(routing_mode: RoutingMode) -> RuntimeConfigOptions {
        RuntimeConfigOptions {
            mixed_port: 7890,
            controller_addr: "127.0.0.1:19090".to_owned(),
            controller_secret: "synth-test-secret".to_owned(),
            proxy_mode: ProxyMode::Rule,
            routing_mode,
            tun_device: "sideveil-tun0".to_owned(),
            routing_mark: 0x0020_0000,
        }
    }

    fn m_bool(map: &Mapping, key: &str) -> Option<bool> {
        map.get(ykey(key)).and_then(Value::as_bool)
    }

    fn m_str<'a>(map: &'a Mapping, key: &str) -> Option<&'a str> {
        map.get(ykey(key)).and_then(Value::as_str)
    }

    fn m_u64(map: &Mapping, key: &str) -> Option<u64> {
        map.get(ykey(key)).and_then(Value::as_u64)
    }

    #[test]
    fn synthesize_tun_mode_enforces_invariants_and_preserves_proxies() {
        let opts = sample_opts(RoutingMode::Tun);
        let rendered = synthesize_mihomo_config(BASE_SUB_YAML, &opts).expect("TUN synthesis");
        let doc: Mapping = serde_yaml_ng::from_str(&rendered).expect("valid YAML output");

        assert_eq!(m_u64(&doc, "mixed-port"), Some(7890));
        assert_eq!(m_bool(&doc, "allow-lan"), Some(false));
        assert_eq!(m_str(&doc, "bind-address"), Some("127.0.0.1"));
        assert_eq!(m_str(&doc, "mode"), Some("rule"));
        assert_eq!(m_bool(&doc, "ipv6"), Some(true));
        assert_eq!(m_bool(&doc, "unified-delay"), Some(true));
        assert_eq!(m_bool(&doc, "tcp-concurrent"), Some(true));
        assert_eq!(m_str(&doc, "find-process-mode"), Some("off"));
        assert_eq!(m_u64(&doc, "routing-mark"), Some(0x0020_0000));

        let tun = doc
            .get(ykey("tun"))
            .and_then(Value::as_mapping)
            .expect("tun");
        assert_eq!(m_bool(tun, "enable"), Some(true));
        assert_eq!(m_str(tun, "device"), Some("sideveil-tun0"));
        assert_eq!(m_str(tun, "stack"), Some("gvisor"));
        assert_eq!(m_bool(tun, "auto-route"), Some(false));
        assert_eq!(m_bool(tun, "auto-detect-interface"), Some(true));
        assert_eq!(m_bool(tun, "strict-route"), Some(false));

        let dns = doc
            .get(ykey("dns"))
            .and_then(Value::as_mapping)
            .expect("dns");
        assert_eq!(m_bool(dns, "enable"), Some(true));
        assert_eq!(m_str(dns, "listen"), Some("127.0.0.1:1053"));
        assert_eq!(m_bool(dns, "ipv6"), Some(true));
        assert_eq!(m_str(dns, "enhanced-mode"), Some("fake-ip"));
        assert_eq!(
            dns_str_list(dns, "proxy-server-nameserver"),
            DEFAULT_PLAIN_NAMESERVERS
        );

        assert_eq!(
            doc.get(ykey("proxies"))
                .and_then(Value::as_sequence)
                .map(Vec::len),
            Some(1)
        );
        assert_eq!(
            doc.get(ykey("rules"))
                .and_then(Value::as_sequence)
                .map(Vec::len),
            Some(2)
        );
    }

    #[test]
    fn synthesize_local_mode_disables_tun_and_injects_secret() {
        let mut opts = sample_opts(RoutingMode::Local);
        opts.proxy_mode = ProxyMode::Global;

        let yaml_with_existing_dns = format!(
            "{BASE_SUB_YAML}\nrouting-mark: 999\ndns:\n  enable: true\n  ipv6: false\n  listen: 0.0.0.0:53\n  nameserver:\n    - 9.9.9.9\n  nameserver-policy:\n    '+.example.invalid':\n      - https://dns.example.invalid/dns-query\n"
        );
        let rendered =
            synthesize_mihomo_config(&yaml_with_existing_dns, &opts).expect("Local synthesis");
        let doc: Mapping = serde_yaml_ng::from_str(&rendered).expect("valid YAML output");

        assert_eq!(m_bool(&doc, "allow-lan"), Some(false));
        assert_eq!(m_bool(&doc, "ipv6"), Some(true));
        assert_eq!(m_str(&doc, "mode"), Some("global"));
        assert_eq!(m_str(&doc, "secret"), Some("synth-test-secret"));
        assert!(doc.get(ykey("routing-mark")).is_none());

        let tun = doc
            .get(ykey("tun"))
            .and_then(Value::as_mapping)
            .expect("tun");
        assert_eq!(m_bool(tun, "enable"), Some(false));
        assert_eq!(m_bool(tun, "auto-route"), Some(false));

        let dns = doc
            .get(ykey("dns"))
            .and_then(Value::as_mapping)
            .expect("dns");
        assert_eq!(m_bool(dns, "enable"), Some(true));
        assert_eq!(m_str(dns, "listen"), Some("127.0.0.1:1053"));
        assert_eq!(m_bool(dns, "ipv6"), Some(true));
        assert!(dns.get(ykey("proxy-server-nameserver")).is_none());
    }

    fn dns_str_list<'a>(dns: &'a Mapping, key: &str) -> Vec<&'a str> {
        dns.get(ykey(key))
            .and_then(Value::as_sequence)
            .expect("expected sequence")
            .iter()
            .filter_map(Value::as_str)
            .collect()
    }

    fn synthesize_dns(yaml: &str) -> Mapping {
        let opts = sample_opts(RoutingMode::Tun);
        let rendered = synthesize_mihomo_config(yaml, &opts).expect("synthesis");
        let doc: Mapping = serde_yaml_ng::from_str(&rendered).expect("valid YAML output");
        doc.get(ykey("dns"))
            .and_then(Value::as_mapping)
            .expect("dns block")
            .clone()
    }

    #[test]
    fn existing_dns_strips_system_default_ns_and_preserves_nameserver_policy() {
        let yaml = format!(
            "{BASE_SUB_YAML}\ndns:\n  enable: true\n  ipv6: false\n  default-nameserver:\n    - system\n    - 180.76.76.76\n    - 2400:3200::1\n  nameserver-policy:\n    '+.example.invalid':\n      - 223.5.5.5\n"
        );
        let dns = synthesize_dns(&yaml);
        assert_eq!(m_bool(&dns, "ipv6"), Some(true));
        assert_eq!(
            dns_str_list(&dns, "default-nameserver"),
            vec!["180.76.76.76", "2400:3200::1"]
        );
        assert!(dns.get(ykey("proxy-server-nameserver")).is_none());

        let system_only_yaml =
            format!("{BASE_SUB_YAML}\ndns:\n  enable: true\n  default-nameserver:\n    - system\n");
        let dns = synthesize_dns(&system_only_yaml);
        assert_eq!(m_bool(&dns, "ipv6"), Some(true));
        assert_eq!(
            dns_str_list(&dns, "default-nameserver"),
            DEFAULT_PLAIN_NAMESERVERS
        );
        assert_eq!(
            dns_str_list(&dns, "proxy-server-nameserver"),
            DEFAULT_PLAIN_NAMESERVERS
        );
    }

    #[test]
    fn missing_dns_block_enables_ipv6_and_default_proxy_server_nameserver() {
        let dns = synthesize_dns(BASE_SUB_YAML);
        assert_eq!(m_bool(&dns, "ipv6"), Some(true));
        assert_eq!(
            dns_str_list(&dns, "proxy-server-nameserver"),
            DEFAULT_PLAIN_NAMESERVERS
        );
    }
}
