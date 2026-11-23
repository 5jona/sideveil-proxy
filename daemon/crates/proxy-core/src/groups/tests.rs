use super::*;

const SAMPLE_YAML: &str = r#"
proxies:
  - { name: "SG-Static-Mieru-04", type: mieru, server: sg1.example.invalid, port: 443 }
  - { name: "SG-Static-AnyTLS-01", type: anytls, server: sg2.example.invalid, port: 443 }
  - { name: "JP-Hy2-01", type: hysteria2, server: jp1.example.invalid, port: 8443 }
proxy-groups:
  - { name: "Primary-Select", type: select, proxies: ["Auto-URLTest", "SG-Static-Mieru-04", "SG-Static-AnyTLS-01", DIRECT] }
  - { name: "Auto-URLTest", type: url-test, include-all-proxies: true }
  - { name: "Failover-Group", type: fallback, proxies: ["SG-Static-Mieru-04", "JP-Hy2-01", PASS] }
"#;

#[test]
fn parse_static_groups_preserves_order_protocols_and_saved_selection() {
    let mut saved = BTreeMap::new();
    saved.insert(
        "Primary-Select".to_owned(),
        "SG-Static-AnyTLS-01".to_owned(),
    );

    let groups = parse_static_groups(SAMPLE_YAML, &saved).expect("static groups");
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[0].name, "Primary-Select");
    assert_eq!(groups[0].group_type, "Selector");
    assert!(groups[0].selectable);
    assert_eq!(groups[0].selected, "SG-Static-AnyTLS-01");
    assert_eq!(groups[0].nodes[0].protocol, "URLTest");
    assert_eq!(groups[0].nodes[1].protocol, "Mieru");
    assert_eq!(groups[0].nodes[2].protocol, "AnyTLS");
    assert_eq!(groups[0].nodes[3].protocol, "Direct");

    assert_eq!(groups[1].name, "Auto-URLTest");
    assert_eq!(groups[1].group_type, "URLTest");
    assert!(!groups[1].selectable);
    assert_eq!(groups[1].nodes.len(), 3);
    assert_eq!(groups[1].nodes[2].protocol, "Hysteria2");

    assert_eq!(groups[2].name, "Failover-Group");
    assert_eq!(groups[2].group_type, "Fallback");
    assert!(!groups[2].selectable);
    assert_eq!(groups[2].nodes[2].protocol, "Pass");

    assert_eq!(
        extract_group_order(SAMPLE_YAML),
        vec![
            "Primary-Select".to_owned(),
            "Auto-URLTest".to_owned(),
            "Failover-Group".to_owned()
        ]
    );
}
