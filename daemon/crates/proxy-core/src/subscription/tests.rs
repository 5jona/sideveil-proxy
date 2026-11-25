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

fn encode_base64_std(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let (chunks, rem) = input.as_chunks::<3>();
    for c in chunks {
        out.push(TABLE[(c[0] >> 2) as usize] as char);
        out.push(TABLE[(((c[0] & 0x03) << 4) | (c[1] >> 4)) as usize] as char);
        out.push(TABLE[(((c[1] & 0x0f) << 2) | (c[2] >> 6)) as usize] as char);
        out.push(TABLE[(c[2] & 0x3f) as usize] as char);
    }
    match rem.len() {
        1 => {
            out.push(TABLE[(rem[0] >> 2) as usize] as char);
            out.push(TABLE[((rem[0] & 0x03) << 4) as usize] as char);
            out.push_str("==");
        }
        2 => {
            out.push(TABLE[(rem[0] >> 2) as usize] as char);
            out.push(TABLE[(((rem[0] & 0x03) << 4) | (rem[1] >> 4)) as usize] as char);
            out.push(TABLE[((rem[1] & 0x0f) << 2) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

#[test]
fn normalize_subscription_payload_decodes_base64_proxy_uri_lists() {
    let ss_userinfo = encode_base64_std(b"aes-256-gcm:demo-pass");
    let vmess_json = r#"{"v":"2","ps":"HK-VMess","add":"vmess.example.invalid","port":"443","id":"00000000-0000-0000-0000-000000000002","aid":"0","net":"ws","host":"ws.example.invalid","path":"/ws","tls":"tls"}"#;
    let vmess_b64 = encode_base64_std(vmess_json.as_bytes());
    let uri_list = format!(
        "ss://{ss_userinfo}@ss.example.invalid:8388#JP-SS\n\
         vmess://{vmess_b64}\n\
         vless://00000000-0000-0000-0000-000000000003@[2001:db8::1]:443?security=reality&sni=edge.example.invalid&pbk=pub-key-123&sid=ab12&fp=chrome#US-Reality\n\
         trojan://secret-pass@trojan.example.invalid:443?sni=trojan.example.invalid&allowInsecure=1#SG-Trojan\n\
         hy2://auth-token@hy2.example.invalid:8443?sni=hy2.example.invalid&obfs=salamander&obfs-password=obfs-pw#DE-Hy2\n\
         hysteria2://auth-token@hy2b.example.invalid:8443#DE-Hy2\n\
         tuic://00000000-0000-0000-0000-000000000004%3Atuic-secret@tuic.example.invalid:8443?congestion_control=bbr&udp_relay_mode=native&alpn=h3&sni=tuic.example.invalid&allow_insecure=1#SG-TUIC\n\
         anytls://anytls-secret@anytls.example.invalid:443?sni=anytls.example.invalid&fp=chrome&insecure=1&tfo=0#KR-AnyTLS\n"
    );
    let encoded_sub = encode_base64_std(uri_list.as_bytes());

    let (converted_yaml, parsed) =
        normalize_subscription_payload(&encoded_sub).expect("Base64 URI list should decode");
    assert_eq!(parsed.node_count, 8);
    assert_eq!(parsed.group_count, 2);
    assert_eq!(
        parsed.proxy_names,
        vec![
            "JP-SS",
            "HK-VMess",
            "US-Reality",
            "SG-Trojan",
            "DE-Hy2",
            "DE-Hy2 #2",
            "SG-TUIC",
            "KR-AnyTLS"
        ]
    );
    assert_eq!(parsed.group_names, vec!["PROXY", "Auto"]);
    assert!(converted_yaml.contains("type: reality").not());
    assert!(converted_yaml.contains("reality-opts:"));
    assert!(converted_yaml.contains("server: 2001:db8::1"));
    assert!(converted_yaml.contains("obfs: salamander"));
    assert!(converted_yaml.contains("type: tuic"));
    assert!(converted_yaml.contains("congestion-control: bbr"));
    assert!(converted_yaml.contains("udp-relay-mode: native"));
    assert!(converted_yaml.contains("type: anytls"));
    assert!(converted_yaml.contains("client-fingerprint: chrome"));
}

trait BoolNot {
    fn not(self) -> bool;
}
impl BoolNot for bool {
    fn not(self) -> bool {
        !self
    }
}
