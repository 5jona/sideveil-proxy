//! Safe runtime `ClashMeta` (Mihomo) configuration synthesizer.
//!
//! Preserves subscription `proxies`, `proxy-groups`, `proxy-providers`, `rule-providers`,
//! and `rules` while enforcing `SideVeil` security and Android routing invariants.

use serde_yaml_ng::{Mapping, Value};

use crate::subscription::{SubscriptionError, parse_clash_yaml};
use crate::types::{ProxyMode, RoutingMode};

#[derive(Debug, thiserror::Error)]
pub enum ConfigGenError {
    #[error("subscription validation failed: {0}")]
    Subscription(#[from] SubscriptionError),

    #[error("YAML processing failed: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfigOptions {
    pub mixed_port: u16,
    pub controller_addr: String,
    pub controller_secret: String,
    pub proxy_mode: ProxyMode,
    pub routing_mode: RoutingMode,
    pub tun_device: String,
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
    root.insert(ykey("ipv6"), Value::Bool(false));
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
        if !existing_dns.contains_key(ykey("default-nameserver")) {
            existing_dns.insert(
                ykey("default-nameserver"),
                ystr_seq(&["223.5.5.5", "119.29.29.29"]),
            );
        }
        // Preserve subscription-defined `nameserver-policy` for proxy server hostnames;
        // only inject `proxy-server-nameserver` if the subscription defines neither.
        if !existing_dns.contains_key(ykey("proxy-server-nameserver"))
            && !existing_dns.contains_key(ykey("nameserver-policy"))
        {
            existing_dns.insert(
                ykey("proxy-server-nameserver"),
                ystr_seq(&["223.5.5.5", "119.29.29.29"]),
            );
        }
        return;
    }

    let mut dns = Mapping::new();
    dns.insert(ykey("enable"), Value::Bool(true));
    dns.insert(ykey("listen"), ystr("127.0.0.1:1053"));
    dns.insert(ykey("enhanced-mode"), ystr("fake-ip"));
    dns.insert(ykey("fake-ip-range"), ystr("198.18.0.1/16"));
    dns.insert(
        ykey("default-nameserver"),
        ystr_seq(&["223.5.5.5", "119.29.29.29"]),
    );
    dns.insert(
        ykey("proxy-server-nameserver"),
        ystr_seq(&["223.5.5.5", "119.29.29.29"]),
    );
    dns.insert(ykey("nameserver"), ystr_seq(&["223.5.5.5", "119.29.29.29"]));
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

    #[test]
    fn synthesize_tun_mode_enforces_invariants_and_preserves_proxies() {
        let opts = sample_opts(RoutingMode::Tun);
        let rendered = synthesize_mihomo_config(BASE_SUB_YAML, &opts).expect("TUN synthesis");
        let doc: Mapping = serde_yaml_ng::from_str(&rendered).expect("valid YAML output");

        assert_eq!(
            doc.get(ykey("mixed-port")).and_then(Value::as_u64),
            Some(7890)
        );
        assert_eq!(
            doc.get(ykey("allow-lan")).and_then(Value::as_bool),
            Some(false)
        );
        assert_eq!(
            doc.get(ykey("bind-address")).and_then(Value::as_str),
            Some("127.0.0.1")
        );
        assert_eq!(doc.get(ykey("mode")).and_then(Value::as_str), Some("rule"));
        assert_eq!(doc.get(ykey("ipv6")).and_then(Value::as_bool), Some(false));
        assert_eq!(
            doc.get(ykey("unified-delay")).and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            doc.get(ykey("tcp-concurrent")).and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            doc.get(ykey("find-process-mode")).and_then(Value::as_str),
            Some("off")
        );
        assert_eq!(
            doc.get(ykey("routing-mark")).and_then(Value::as_u64),
            Some(0x0020_0000)
        );

        let tun = doc
            .get(ykey("tun"))
            .and_then(Value::as_mapping)
            .expect("tun block");
        assert_eq!(tun.get(ykey("enable")).and_then(Value::as_bool), Some(true));
        assert_eq!(
            tun.get(ykey("device")).and_then(Value::as_str),
            Some("sideveil-tun0")
        );
        assert_eq!(
            tun.get(ykey("stack")).and_then(Value::as_str),
            Some("gvisor")
        );
        assert_eq!(
            tun.get(ykey("auto-route")).and_then(Value::as_bool),
            Some(false)
        );
        assert_eq!(
            tun.get(ykey("auto-detect-interface"))
                .and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            tun.get(ykey("strict-route")).and_then(Value::as_bool),
            Some(false)
        );

        let dns = doc
            .get(ykey("dns"))
            .and_then(Value::as_mapping)
            .expect("dns block");
        assert_eq!(dns.get(ykey("enable")).and_then(Value::as_bool), Some(true));
        assert_eq!(
            dns.get(ykey("listen")).and_then(Value::as_str),
            Some("127.0.0.1:1053")
        );
        assert_eq!(
            dns.get(ykey("enhanced-mode")).and_then(Value::as_str),
            Some("fake-ip")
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
            "{BASE_SUB_YAML}\nrouting-mark: 999\ndns:\n  enable: true\n  listen: 0.0.0.0:53\n  nameserver:\n    - 9.9.9.9\n  nameserver-policy:\n    '+.example.invalid':\n      - https://dns.example.invalid/dns-query\n"
        );
        let rendered =
            synthesize_mihomo_config(&yaml_with_existing_dns, &opts).expect("Local synthesis");
        let doc: Mapping = serde_yaml_ng::from_str(&rendered).expect("valid YAML output");

        assert_eq!(
            doc.get(ykey("allow-lan")).and_then(Value::as_bool),
            Some(false)
        );
        assert_eq!(
            doc.get(ykey("mode")).and_then(Value::as_str),
            Some("global")
        );
        assert_eq!(
            doc.get(ykey("secret")).and_then(Value::as_str),
            Some("synth-test-secret")
        );
        assert!(doc.get(ykey("routing-mark")).is_none());

        let tun = doc
            .get(ykey("tun"))
            .and_then(Value::as_mapping)
            .expect("tun block");
        assert_eq!(
            tun.get(ykey("enable")).and_then(Value::as_bool),
            Some(false)
        );
        assert_eq!(
            tun.get(ykey("auto-route")).and_then(Value::as_bool),
            Some(false)
        );

        let dns = doc
            .get(ykey("dns"))
            .and_then(Value::as_mapping)
            .expect("dns block");
        assert_eq!(dns.get(ykey("enable")).and_then(Value::as_bool), Some(true));
        assert_eq!(
            dns.get(ykey("listen")).and_then(Value::as_str),
            Some("127.0.0.1:1053")
        );
        assert!(dns.get(ykey("proxy-server-nameserver")).is_none());
    }
}
