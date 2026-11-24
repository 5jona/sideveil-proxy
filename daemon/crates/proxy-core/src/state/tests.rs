use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

fn temp_test_dir() -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "sideveil-proxy-core-state-test-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn sample_stored_sub(url: Option<&str>, updated_at_ms: u64) -> StoredSubscription {
    StoredSubscription {
        id: generate_subscription_id(1_700_000_000_000, 1),
        name: "ExampleSub".to_owned(),
        url: url.map(str::to_owned),
        node_count: 3,
        group_count: 1,
        updated_at_ms,
        user_info: None,
        last_error: None,
    }
}

#[test]
fn atomic_state_and_yaml_round_trip() {
    let dir = temp_test_dir();

    assert_eq!(
        load_state(&dir).expect("default when absent"),
        PersistedState::default()
    );

    let sub = sample_stored_sub(
        Some("https://sub.example.invalid/api/v1/client/subscribe?token=secret"),
        1_700_000_000_000,
    );
    let mut selected_nodes = BTreeMap::new();
    selected_nodes.insert("PROXY".to_owned(), "Node-01".to_owned());
    let state = PersistedState {
        enabled: true,
        proxy_mode: ProxyMode::Global,
        routing_mode: RoutingMode::Local,
        mixed_port: 7891,
        auto_update_hours: 12,
        active_subscription_id: Some(sub.id.clone()),
        subscriptions: vec![sub.clone()],
        selected_nodes,
        advanced: ProxyAdvancedConfig {
            mixed_port: 7891,
            ..ProxyAdvancedConfig::default()
        },
        smart_toggle: SmartToggleConfig::default(),
        app_routing: AppRoutingConfig::default(),
    };

    save_state(&dir, &state).expect("save state");
    let loaded = load_state(&dir).expect("load saved state");
    assert_eq!(loaded, state);

    save_subscription_yaml(&dir, &sub.id, "proxies: []\n").expect("save sub yaml");
    assert_eq!(
        load_subscription_yaml(&dir, &sub.id).expect("load sub yaml"),
        "proxies: []\n"
    );
    remove_subscription_yaml(&dir, &sub.id).expect("remove sub yaml");
    assert!(load_subscription_yaml(&dir, &sub.id).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn subscription_yaml_path_rejects_traversal_and_invalid_chars() {
    let dir = Path::new("/tmp/sideveil-test");
    assert!(subscription_yaml_path(dir, "sub-1700000000-0_ok").is_ok());
    assert!(subscription_yaml_path(dir, "").is_err());
    assert!(subscription_yaml_path(dir, "../etc/passwd").is_err());
    assert!(subscription_yaml_path(dir, "sub/evil").is_err());
    assert!(subscription_yaml_path(dir, "sub..id").is_err());
    assert!(subscription_yaml_path(dir, "UPPERCASE").is_err());
}

#[test]
fn due_for_auto_refresh_checks_boundaries() {
    let base_ms = 1_000_000;
    let remote = sample_stored_sub(
        Some("https://sub.example.invalid/subscribe?token=secret"),
        base_ms,
    );
    let local = sample_stored_sub(None, base_ms);
    let due_at = base_ms + 24 * MS_PER_HOUR;

    assert!(!due_for_auto_refresh(&remote, due_at, 0));
    assert!(!due_for_auto_refresh(&local, due_at, 24));
    assert!(!due_for_auto_refresh(&remote, due_at - 1, 24));
    assert!(due_for_auto_refresh(&remote, due_at, 24));
}

#[test]
fn to_summary_redacts_url() {
    let sub = sample_stored_sub(
        Some("https://user:pass@sub.example.invalid:8443/api/v1/subscribe?token=secret"),
        12345,
    );
    let summary = sub.to_summary();
    assert_eq!(
        summary.display_url.as_deref(),
        Some("https://sub.example.invalid:8443")
    );
    assert!(summary.has_remote_url);

    let local_summary = sample_stored_sub(None, 12345).to_summary();
    assert!(local_summary.display_url.is_none());
    assert!(!local_summary.has_remote_url);
}

#[test]
fn legacy_state_migrates_defaults_and_sanitizes_bounds() {
    let dir = temp_test_dir();
    let legacy_json = r#"{
        "enabled": true,
        "proxyMode": "rule",
        "routingMode": "tun",
        "mixedPort": 7895,
        "autoUpdateHours": 6
    }"#;
    fs::write(dir.join(STATE_FILE_NAME), legacy_json).expect("write legacy state");
    let loaded = load_state(&dir).expect("load legacy state");
    assert_eq!(loaded.mixed_port, 7895);
    assert_eq!(loaded.advanced.mixed_port, 7895);
    assert_eq!(loaded.advanced.tun_stack, crate::types::TunStack::Mixed);
    assert!(loaded.advanced.sniff_enabled);
    assert_eq!(loaded.advanced.quic_mode, crate::types::QuicMode::Reject);
    assert_eq!(loaded.app_routing.mode, crate::types::AppRoutingMode::Off);
    assert!(!loaded.smart_toggle.enabled);
    assert_eq!(
        loaded.smart_toggle.openclash_port,
        crate::DEFAULT_OPENCLASH_PORT
    );

    let mut dirty = PersistedState {
        advanced: ProxyAdvancedConfig {
            mixed_port: 80,
            ..ProxyAdvancedConfig::default()
        },
        smart_toggle: SmartToggleConfig {
            enabled: true,
            trusted_ssids: vec![
                "  HomeWifi-5G  ".to_owned(),
                String::new(),
                "   ".to_owned(),
                "HomeWifi-5G".to_owned(),
                "Lab-LAN".to_owned(),
            ],
            probe_openclash: true,
            openclash_port: 0,
            auto_disable_on_lan: true,
            auto_enable_outside_lan: true,
        },
        ..PersistedState::default()
    };
    dirty.sanitize();
    assert_eq!(dirty.mixed_port, 1024);
    assert_eq!(dirty.advanced.mixed_port, 1024);
    assert_eq!(
        dirty.smart_toggle.openclash_port,
        crate::DEFAULT_OPENCLASH_PORT
    );
    assert_eq!(
        dirty.smart_toggle.trusted_ssids,
        vec!["HomeWifi-5G".to_owned(), "Lab-LAN".to_owned()]
    );
    let _ = fs::remove_dir_all(&dir);
}
