use super::dns::DEFAULT_PLAIN_NAMESERVERS;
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

#[test]
fn existing_dns_strips_system_resolvers_and_preserves_nameserver_policy() {
    let yaml = format!(
        "{BASE_SUB_YAML}\ndns:\n  enable: true\n  ipv6: false\n  default-nameserver:\n    - system\n    - 180.76.76.76\n    - 2400:3200::1\n  nameserver:\n    - system\n    - 9.9.9.9\n  fallback:\n    - system\n    - https://1.1.1.1/dns-query\n  nameserver-policy:\n    '+.example.invalid':\n      - 223.5.5.5\n"
    );
    let dns = synthesize_dns(&yaml);
    assert_eq!(m_bool(&dns, "ipv6"), Some(true));
    assert_eq!(
        dns_str_list(&dns, "default-nameserver"),
        vec!["180.76.76.76", "2400:3200::1"]
    );
    assert_eq!(dns_str_list(&dns, "nameserver"), vec!["9.9.9.9"]);
    assert_eq!(
        dns_str_list(&dns, "fallback"),
        vec!["https://1.1.1.1/dns-query"]
    );
    assert!(dns.get(ykey("proxy-server-nameserver")).is_none());

    let system_only_yaml = format!(
        "{BASE_SUB_YAML}\ndns:\n  enable: true\n  default-nameserver:\n    - system\n  nameserver:\n    - system\n"
    );
    let dns = synthesize_dns(&system_only_yaml);
    assert_eq!(m_bool(&dns, "ipv6"), Some(true));
    assert_eq!(
        dns_str_list(&dns, "default-nameserver"),
        DEFAULT_PLAIN_NAMESERVERS
    );
    assert_eq!(dns_str_list(&dns, "nameserver"), DEFAULT_PLAIN_NAMESERVERS);
    assert_eq!(
        dns_str_list(&dns, "proxy-server-nameserver"),
        DEFAULT_PLAIN_NAMESERVERS
    );
}

#[test]
fn strips_conflicting_ports_ui_keys_and_respects_custom_synthesis_options() {
    let yaml = format!(
        "{BASE_SUB_YAML}\nport: 7891\nsocks-port: 7892\nredir-port: 7893\ntproxy-port: 7894\nexternal-ui: /sdcard/ui\nexternal-controller-tls: 0.0.0.0:9443\n"
    );
    let opts = sample_opts(RoutingMode::Tun);
    let custom = ProxySynthesisOptions {
        log_level: "info".to_owned(),
        tun_stack: "system".to_owned(),
        ..ProxySynthesisOptions::default()
    };
    let rendered =
        synthesize_mihomo_config_with_options(&yaml, &opts, &custom).expect("custom synthesis");
    let doc: Mapping = serde_yaml_ng::from_str(&rendered).expect("valid YAML output");

    for stripped in [
        "port",
        "socks-port",
        "redir-port",
        "tproxy-port",
        "external-ui",
        "external-controller-tls",
    ] {
        assert!(
            doc.get(ykey(stripped)).is_none(),
            "expected conflicting key {stripped} to be stripped"
        );
    }
    assert_eq!(m_str(&doc, "log-level"), Some("info"));
    let tun = doc
        .get(ykey("tun"))
        .and_then(Value::as_mapping)
        .expect("tun");
    assert_eq!(m_str(tun, "stack"), Some("system"));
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

#[test]
fn openclash_advanced_options_synthesize_sniffer_redir_host_and_allow_lan() {
    let adv = crate::types::ProxyAdvancedConfig {
        ipv6: false,
        tun_stack: crate::types::TunStack::Mixed,
        unified_delay: false,
        tcp_concurrent: false,
        dns_enhanced_mode: DnsEnhancedMode::RedirHost,
        sniff_enabled: true,
        allow_lan: true,
        log_level: crate::types::CoreLogLevel::Debug,
        mixed_port: 7895,
    };
    let mut opts = sample_opts(RoutingMode::Tun);
    opts.mixed_port = adv.mixed_port;
    let synthesis = ProxySynthesisOptions::from_advanced(&adv);
    let rendered =
        synthesize_mihomo_config_with_options(BASE_SUB_YAML, &opts, &synthesis).expect("synth");
    let doc: Mapping = serde_yaml_ng::from_str(&rendered).expect("valid YAML");

    assert_eq!(m_u64(&doc, "mixed-port"), Some(7895));
    assert_eq!(m_bool(&doc, "allow-lan"), Some(true));
    assert_eq!(m_str(&doc, "bind-address"), Some("*"));
    assert_eq!(m_bool(&doc, "ipv6"), Some(false));
    assert_eq!(m_bool(&doc, "unified-delay"), Some(false));
    assert_eq!(m_bool(&doc, "tcp-concurrent"), Some(false));
    assert_eq!(m_str(&doc, "log-level"), Some("debug"));

    let tun = doc
        .get(ykey("tun"))
        .and_then(Value::as_mapping)
        .expect("tun");
    assert_eq!(m_str(tun, "stack"), Some("mixed"));

    let dns = doc
        .get(ykey("dns"))
        .and_then(Value::as_mapping)
        .expect("dns");
    assert_eq!(m_bool(dns, "ipv6"), Some(false));
    assert_eq!(m_str(dns, "enhanced-mode"), Some("redir-host"));
    assert!(dns.get(ykey("fake-ip-range")).is_none());

    let sniffer = doc
        .get(ykey("sniffer"))
        .and_then(Value::as_mapping)
        .expect("sniffer block");
    assert_eq!(m_bool(sniffer, "enable"), Some(true));
    assert_eq!(m_bool(sniffer, "parse-pure-ip"), Some(true));
    let protocols = sniffer
        .get(ykey("sniff"))
        .and_then(Value::as_mapping)
        .expect("sniff protocols");
    assert!(protocols.contains_key(ykey("TLS")));
    assert!(protocols.contains_key(ykey("HTTP")));
    assert!(protocols.contains_key(ykey("QUIC")));
}
