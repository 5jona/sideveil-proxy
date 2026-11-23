use super::*;

const SAMPLE_CLASH_META_YAML: &str = r#"
mixed-port: 7890
proxies:
  - { name: "Node-VLESS-01", type: vless, server: node-alpha.example.invalid, port: 443, uuid: "00000000-0000-0000-0000-000000000001", tls: true }
  - { name: "Node-Hy2-02", type: hysteria2, server: node-beta.example.invalid, port: 8443, password: "placeholder-password" }
  - { name: "Node-SS-03", type: ss, server: node-gamma.example.invalid, port: 8388, cipher: aes-256-gcm, password: "placeholder-password" }
proxy-groups:
  - { name: "PROXY", type: select, proxies: ["AUTO", "Node-VLESS-01", "Node-Hy2-02", "Node-SS-03"] }
  - { name: "AUTO", type: url-test, url: "https://www.gstatic.com/generate_204", interval: 300, proxies: ["Node-VLESS-01", "Node-Hy2-02"] }
rules:
  - MATCH,PROXY
"#;

#[test]
fn parse_valid_clash_meta_yaml_extracts_nodes_and_groups() {
    let parsed = parse_clash_yaml(SAMPLE_CLASH_META_YAML).expect("valid ClashMeta YAML");
    assert_eq!(parsed.node_count, 3);
    assert_eq!(parsed.group_count, 2);
    assert_eq!(
        parsed.proxy_names,
        vec!["Node-VLESS-01", "Node-Hy2-02", "Node-SS-03"]
    );
    assert_eq!(parsed.group_names, vec!["PROXY", "AUTO"]);
}

#[test]
fn parse_provider_only_yaml_succeeds() {
    let yaml = r#"
proxy-providers:
  provider-alpha: { type: http, url: "https://sub.example.invalid/p.yaml", path: ./p/a.yaml }
proxy-groups:
  - { name: "SelectGroup", type: select, use: [provider-alpha] }
"#;
    let parsed = parse_clash_yaml(yaml).expect("provider-only YAML should succeed");
    assert_eq!(parsed.node_count, 0);
    assert_eq!(parsed.group_count, 1);
    assert_eq!(parsed.proxy_names, Vec::<String>::new());
    assert_eq!(parsed.group_names, vec!["SelectGroup"]);
}

#[test]
fn parse_empty_or_invalid_yaml_fails() {
    for bad in ["", "- just\n- a\n- list\n"] {
        assert!(matches!(
            parse_clash_yaml(bad),
            Err(SubscriptionError::TopLevelNotMapping)
        ));
    }
    assert!(matches!(
        parse_clash_yaml("mixed-port: 7890\nproxies: []\n"),
        Err(SubscriptionError::NoProxies)
    ));
    assert!(matches!(
        parse_clash_yaml("proxies: [unclosed"),
        Err(SubscriptionError::Yaml(_))
    ));
}

#[test]
fn parse_user_info_handles_diverse_formats() {
    let full =
        parse_user_info("upload=1234; download=5678; total=100000; expire=1893456000").unwrap();
    assert_eq!(
        full,
        SubscriptionUserInfo {
            upload_bytes: 1234,
            download_bytes: 5678,
            total_bytes: 100_000,
            expire_epoch_secs: Some(1_893_456_000),
        }
    );

    let messy =
        parse_user_info("  UPLOAD = 42 ; Download=99 ; total=1.5e10 ; expire=never ; extra=abc ")
            .unwrap();
    assert_eq!(
        messy,
        SubscriptionUserInfo {
            upload_bytes: 42,
            download_bytes: 99,
            total_bytes: 0,
            expire_epoch_secs: None,
        }
    );

    assert!(parse_user_info("").is_none());
    assert!(parse_user_info("upload=1e5; download=NaN; foo=123").is_none());
}

#[test]
fn redact_and_validate_url_enforces_security() {
    assert_eq!(
        redact_url("https://sub.example.invalid/api/v1/client/subscribe?token=secret"),
        "https://sub.example.invalid"
    );
    assert_eq!(
        redact_url("HTTPS://user:pass@sub.example.invalid:8443/sub?token=1#frag"),
        "https://sub.example.invalid:8443"
    );
    assert_eq!(
        redact_url("http://sub.example.invalid?token=secret"),
        "http://sub.example.invalid"
    );

    assert!(
        validate_subscription_url(
            "https://sub.example.invalid/api/v1/client/subscribe?token=placeholder"
        )
        .is_ok()
    );
    assert!(validate_subscription_url("http://127.0.0.1:8080/sub").is_ok());
    assert!(validate_subscription_url("").is_err());
    assert!(validate_subscription_url("ftp://sub.example.invalid/sub").is_err());
    assert!(validate_subscription_url("https:///no-host").is_err());
    assert!(validate_subscription_url("https://sub.example.invalid/sub\ninjected").is_err());
    assert!(validate_subscription_url("https://sub.example.invalid/with space").is_err());
}
