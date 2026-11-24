use super::dns::{
    DEFAULT_DOMESTIC_DOH_NAMESERVERS, DEFAULT_FAKE_IP_FILTER, DEFAULT_FALLBACK_NAMESERVERS,
    DEFAULT_PLAIN_NAMESERVERS,
};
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

fn str_list<'a>(map: &'a Mapping, key: &str) -> Vec<&'a str> {
    map.get(ykey(key))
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
fn synthesize_tun_mode_enforces_dual_stack_profile_dns_and_sniffer() {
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

    let profile = doc
        .get(ykey("profile"))
        .and_then(Value::as_mapping)
        .expect("profile");
    assert_eq!(m_bool(profile, "store-selected"), Some(true));
    assert_eq!(m_bool(profile, "store-fake-ip"), Some(true));

    let tun = doc
        .get(ykey("tun"))
        .and_then(Value::as_mapping)
        .expect("tun");
    assert_eq!(m_bool(tun, "enable"), Some(true));
    assert_eq!(m_str(tun, "device"), Some("sideveil-tun0"));
    assert_eq!(m_str(tun, "stack"), Some("mixed"));
    assert_eq!(m_u64(tun, "mtu"), Some(1500));
    assert_eq!(str_list(tun, "inet4-address"), vec!["172.19.0.1/30"]);
    assert_eq!(
        str_list(tun, "inet6-address"),
        vec!["fdfe:dcba:9876::1/126"]
    );
    assert_eq!(m_bool(tun, "auto-route"), Some(false));
    assert_eq!(m_bool(tun, "auto-detect-interface"), Some(true));
    assert_eq!(m_bool(tun, "strict-route"), Some(false));
    assert_eq!(str_list(tun, "dns-hijack"), vec!["any:53", "tcp://any:53"]);

    let dns = doc
        .get(ykey("dns"))
        .and_then(Value::as_mapping)
        .expect("dns");
    assert_eq!(m_bool(dns, "enable"), Some(true));
    assert_eq!(m_str(dns, "listen"), Some("127.0.0.1:1053"));
    assert_eq!(m_bool(dns, "ipv6"), Some(true));
    assert_eq!(m_bool(dns, "respect-rules"), Some(true));
    assert_eq!(m_str(dns, "enhanced-mode"), Some("fake-ip"));
    assert_eq!(m_str(dns, "fake-ip-range"), Some("198.18.0.1/16"));
    assert_eq!(m_str(dns, "fake-ip-range6"), Some("fc00::/18"));
    assert_eq!(
        str_list(dns, "default-nameserver"),
        DEFAULT_PLAIN_NAMESERVERS
    );
    assert_eq!(
        str_list(dns, "proxy-server-nameserver"),
        DEFAULT_PLAIN_NAMESERVERS
    );
    assert_eq!(
        str_list(dns, "nameserver"),
        DEFAULT_DOMESTIC_DOH_NAMESERVERS
    );
    assert_eq!(str_list(dns, "fallback"), DEFAULT_FALLBACK_NAMESERVERS);

    let fake_filter = str_list(dns, "fake-ip-filter");
    for required in DEFAULT_FAKE_IP_FILTER {
        assert!(
            fake_filter.contains(required),
            "missing fake-ip-filter entry {required}"
        );
    }

    let sniffer = doc
        .get(ykey("sniffer"))
        .and_then(Value::as_mapping)
        .expect("default sniffer block");
    assert_eq!(m_bool(sniffer, "enable"), Some(true));
    assert_eq!(m_bool(sniffer, "force-dns-mapping"), Some(true));
    assert_eq!(m_bool(sniffer, "parse-pure-ip"), Some(true));
    assert_eq!(
        str_list(sniffer, "skip-domain"),
        vec!["Mijia Cloud", "+.push.apple.com"]
    );
    let protocols = sniffer
        .get(ykey("sniff"))
        .and_then(Value::as_mapping)
        .expect("sniff protocols");
    let tls = protocols
        .get(ykey("TLS"))
        .and_then(Value::as_mapping)
        .expect("TLS");
    assert_eq!(m_bool(tls, "override-destination"), Some(true));
    let tls_ports: Vec<u64> = tls
        .get(ykey("ports"))
        .and_then(Value::as_sequence)
        .expect("TLS ports")
        .iter()
        .filter_map(Value::as_u64)
        .collect();
    assert_eq!(tls_ports, vec![443, 8443, 5228, 5229, 5230]);
}

#[test]
fn existing_dns_strips_system_enforces_respect_rules_and_merges_fake_ip_filter() {
    let yaml = format!(
        "{BASE_SUB_YAML}\ndns:\n  enable: true\n  ipv6: false\n  fake-ip-filter:\n    - '*.custom.lan'\n    - '*.lan'\n  default-nameserver:\n    - system\n    - 180.76.76.76\n  nameserver:\n    - system\n    - 9.9.9.9\n  fallback:\n    - system\n    - https://1.1.1.1/dns-query\n  nameserver-policy:\n    '+.example.invalid':\n      - 223.5.5.5\n"
    );
    let dns = synthesize_dns(&yaml);
    assert_eq!(m_bool(&dns, "ipv6"), Some(true));
    assert_eq!(m_bool(&dns, "respect-rules"), Some(true));
    assert_eq!(m_str(&dns, "fake-ip-range6"), Some("fc00::/18"));
    assert_eq!(str_list(&dns, "default-nameserver"), vec!["180.76.76.76"]);
    assert_eq!(str_list(&dns, "nameserver"), vec!["9.9.9.9"]);
    assert_eq!(
        str_list(&dns, "proxy-server-nameserver"),
        DEFAULT_PLAIN_NAMESERVERS
    );
    let filter = str_list(&dns, "fake-ip-filter");
    assert!(filter.contains(&"*.custom.lan"));
    assert!(filter.contains(&"+.mtalk.google.com"));
    assert_eq!(filter.iter().filter(|&&e| e == "*.lan").count(), 1);

    let system_only_yaml = format!(
        "{BASE_SUB_YAML}\ndns:\n  enable: true\n  default-nameserver:\n    - system\n  nameserver:\n    - system\n"
    );
    let dns2 = synthesize_dns(&system_only_yaml);
    assert_eq!(
        str_list(&dns2, "default-nameserver"),
        DEFAULT_PLAIN_NAMESERVERS
    );
    assert_eq!(
        str_list(&dns2, "nameserver"),
        DEFAULT_DOMESTIC_DOH_NAMESERVERS
    );
}

#[test]
fn ipv6_disabled_and_redir_host_omit_ipv6_tun_and_fake_ip_ranges() {
    let adv = crate::types::ProxyAdvancedConfig {
        ipv6: false,
        tun_stack: crate::types::TunStack::System,
        unified_delay: false,
        tcp_concurrent: false,
        dns_enhanced_mode: DnsEnhancedMode::RedirHost,
        sniff_enabled: false,
        allow_lan: true,
        log_level: crate::types::CoreLogLevel::Debug,
        mixed_port: 7895,
        quic_mode: crate::types::QuicMode::Allow,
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
    assert!(doc.get(ykey("sniffer")).is_none());

    let tun = doc
        .get(ykey("tun"))
        .and_then(Value::as_mapping)
        .expect("tun");
    assert_eq!(m_str(tun, "stack"), Some("system"));
    assert_eq!(str_list(tun, "inet4-address"), vec!["172.19.0.1/30"]);
    assert!(tun.get(ykey("inet6-address")).is_none());

    let dns = doc
        .get(ykey("dns"))
        .and_then(Value::as_mapping)
        .expect("dns");
    assert_eq!(m_bool(dns, "ipv6"), Some(false));
    assert_eq!(m_str(dns, "enhanced-mode"), Some("redir-host"));
    assert!(dns.get(ykey("fake-ip-range")).is_none());
    assert!(dns.get(ykey("fake-ip-range6")).is_none());
}

#[test]
fn strips_conflicting_root_keys_and_disables_tun_in_local_mode() {
    let yaml = format!(
        "{BASE_SUB_YAML}\nport: 7891\nsocks-port: 7892\nredir-port: 7893\ntproxy-port: 7894\nexternal-ui: /sdcard/ui\nexternal-controller-tls: 0.0.0.0:9443\nrouting-mark: 999\n"
    );
    let mut opts = sample_opts(RoutingMode::Local);
    opts.proxy_mode = ProxyMode::Global;
    let rendered = synthesize_mihomo_config(&yaml, &opts).expect("local synthesis");
    let doc: Mapping = serde_yaml_ng::from_str(&rendered).expect("valid YAML");

    for stripped in [
        "port",
        "socks-port",
        "redir-port",
        "tproxy-port",
        "external-ui",
        "external-controller-tls",
        "routing-mark",
    ] {
        assert!(
            doc.get(ykey(stripped)).is_none(),
            "expected {stripped} removed"
        );
    }
    assert_eq!(m_str(&doc, "mode"), Some("global"));
    let tun = doc
        .get(ykey("tun"))
        .and_then(Value::as_mapping)
        .expect("tun");
    assert_eq!(m_bool(tun, "enable"), Some(false));
}
