//! Unit tests for advanced OpenClash config RPCs and smart-toggle controller transitions.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use proxy_core::rpc::{ProxySettingsResponse, methods};
use proxy_core::state::load_state;
use proxy_core::types::{
    AppRoutingMode, CoreLogLevel, DnsEnhancedMode, QuicMode, SmartNetworkEnv, TunStack,
};
use serde_json::{Value, json};
use sideveil_protocol::rpc::RpcRequest;
use sideveil_protocol::sensor::{NetworkContextSnapshot, NetworkTransportKind};

use super::ProxyController;

fn temp_data_dir() -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "sideveil-proxy-daemon-settings-test-{}-{id}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

async fn call_ok(ctrl: &Arc<ProxyController>, method: &str, params: Option<Value>) -> Value {
    ctrl.handle_rpc(RpcRequest::new("1", method, params))
        .await
        .result
        .expect(method)
}

#[tokio::test]
async fn settings_rpcs_persist_advanced_and_smart_toggle_configs() {
    let dir = temp_data_dir();
    let ctrl = Arc::new(ProxyController::new(dir.clone(), dir.join("no-mihomo")));

    let initial: ProxySettingsResponse =
        serde_json::from_value(call_ok(&ctrl, methods::PROXY_GET_SETTINGS, None).await)
            .expect("decode initial settings");
    assert_eq!(initial.advanced.tun_stack, TunStack::Mixed);
    assert!(initial.advanced.sniff_enabled);
    assert_eq!(initial.advanced.quic_mode, QuicMode::Reject);
    assert_eq!(initial.advanced.dns_enhanced_mode, DnsEnhancedMode::FakeIp);
    assert_eq!(initial.app_routing.mode, AppRoutingMode::Off);
    assert!(!initial.smart_toggle.enabled);

    let updated: ProxySettingsResponse = serde_json::from_value(
        call_ok(
            &ctrl,
            methods::PROXY_UPDATE_ADVANCED_CONFIG,
            Some(json!({
                "ipv6": false,
                "tunStack": "system",
                "dnsEnhancedMode": "redir-host",
                "sniffEnabled": false,
                "allowLan": true,
                "logLevel": "info",
                "mixedPort": 7899,
                "quicMode": "allow"
            })),
        )
        .await,
    )
    .expect("decode updated advanced");
    assert!(!updated.advanced.ipv6);
    assert_eq!(updated.advanced.tun_stack, TunStack::System);
    assert_eq!(
        updated.advanced.dns_enhanced_mode,
        DnsEnhancedMode::RedirHost
    );
    assert!(!updated.advanced.sniff_enabled);
    assert!(updated.advanced.allow_lan);
    assert_eq!(updated.advanced.log_level, CoreLogLevel::Info);
    assert_eq!(updated.advanced.mixed_port, 7899);
    assert_eq!(updated.advanced.quic_mode, QuicMode::Allow);

    let smart_updated: ProxySettingsResponse = serde_json::from_value(
        call_ok(
            &ctrl,
            methods::PROXY_UPDATE_SMART_TOGGLE,
            Some(json!({
                "enabled": true,
                "trustedSsids": [" HomeWifi-5G ", "HomeWifi-5G", "Lab-LAN", ""],
                "probeOpenclash": false,
                "openclashPort": 9091,
                "autoDisableOnLan": true,
                "autoEnableOutsideLan": true
            })),
        )
        .await,
    )
    .expect("decode updated smart toggle");
    assert!(smart_updated.smart_toggle.enabled);
    assert_eq!(
        smart_updated.smart_toggle.trusted_ssids,
        vec!["HomeWifi-5G".to_owned(), "Lab-LAN".to_owned()]
    );
    assert_eq!(smart_updated.smart_toggle.openclash_port, 9091);

    let persisted = load_state(&dir).expect("reload persisted state");
    assert_eq!(persisted.mixed_port, 7899);
    assert_eq!(persisted.advanced.mixed_port, 7899);
    assert_eq!(persisted.advanced.tun_stack, TunStack::System);
    assert_eq!(persisted.advanced.quic_mode, QuicMode::Allow);
    assert_eq!(persisted.smart_toggle.openclash_port, 9091);

    let status = ctrl.get_status().await;
    assert_eq!(status.mixed_port, 7899);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn app_routing_rpcs_persist_and_toggle_packages() {
    let dir = temp_data_dir();
    let ctrl = Arc::new(ProxyController::new(dir.clone(), dir.join("no-mihomo")));

    let app_routed: ProxySettingsResponse = serde_json::from_value(
        call_ok(
            &ctrl,
            methods::PROXY_SET_APP_ROUTING,
            Some(json!({
                "mode": "bypass",
                "packages": [" com.example.bank ", "com.example.bank", ""]
            })),
        )
        .await,
    )
    .expect("decode app routing");
    assert_eq!(app_routed.app_routing.mode, AppRoutingMode::Bypass);
    assert_eq!(
        app_routed.app_routing.packages,
        vec!["com.example.bank".to_owned()]
    );

    let toggled: ProxySettingsResponse = serde_json::from_value(
        call_ok(
            &ctrl,
            methods::PROXY_TOGGLE_APP_PACKAGE,
            Some(json!({ "packageName": "com.example.chat", "routed": false })),
        )
        .await,
    )
    .expect("decode toggled");
    assert_eq!(
        toggled.app_routing.packages,
        vec!["com.example.bank".to_owned(), "com.example.chat".to_owned()]
    );

    let persisted = load_state(&dir).expect("reload persisted state");
    assert_eq!(persisted.app_routing.mode, AppRoutingMode::Bypass);
    assert_eq!(
        persisted.app_routing.packages,
        vec!["com.example.bank".to_owned(), "com.example.chat".to_owned()]
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn network_context_changes_update_environment_and_respect_manual_override() {
    let dir = temp_data_dir();
    let ctrl = Arc::new(ProxyController::new(dir.clone(), dir.join("no-mihomo")));

    call_ok(
        &ctrl,
        methods::PROXY_UPDATE_SMART_TOGGLE,
        Some(json!({
            "enabled": true,
            "trustedSsids": ["HomeWifi-5G"],
            "probeOpenclash": false,
            "autoDisableOnLan": true,
            "autoEnableOutsideLan": true
        })),
    )
    .await;

    // 1. Connect to trusted Wi-Fi -> detected as TrustedWifi.
    ctrl.on_network_context_changed(NetworkContextSnapshot {
        transport: NetworkTransportKind::Wifi,
        ssid: Some("\"HomeWifi-5G\"".to_owned()),
        ..NetworkContextSnapshot::default()
    })
    .await;
    let s1: ProxySettingsResponse =
        serde_json::from_value(call_ok(&ctrl, methods::PROXY_GET_SETTINGS, None).await)
            .expect("decode s1");
    assert_eq!(s1.smart_state.environment, SmartNetworkEnv::TrustedWifi);
    assert_eq!(s1.smart_state.current_ssid.as_deref(), Some("HomeWifi-5G"));

    // 2. Manual disable/override on current Wi-Fi sets manual_override until env changes.
    call_ok(
        &ctrl,
        methods::PROXY_SET_ENABLED,
        Some(json!({ "enabled": false })),
    )
    .await;
    assert!(ctrl.inner.lock().await.manual_override);

    // Same Wi-Fi context event keeps manual_override intact.
    ctrl.on_network_context_changed(NetworkContextSnapshot {
        transport: NetworkTransportKind::Wifi,
        ssid: Some("HomeWifi-5G".to_owned()),
        ..NetworkContextSnapshot::default()
    })
    .await;
    assert!(ctrl.inner.lock().await.manual_override);

    // 3. Switch to Cellular -> environment transitions to External and clears manual_override.
    ctrl.on_network_context_changed(NetworkContextSnapshot {
        transport: NetworkTransportKind::Cellular,
        ..NetworkContextSnapshot::default()
    })
    .await;
    assert!(!ctrl.inner.lock().await.manual_override);
    let s2: ProxySettingsResponse =
        serde_json::from_value(call_ok(&ctrl, methods::PROXY_GET_SETTINGS, None).await)
            .expect("decode s2");
    assert_eq!(s2.smart_state.environment, SmartNetworkEnv::External);
    assert!(s2.smart_state.current_ssid.is_none());

    // 4. Explicit evaluateSmartToggle runs cleanly and returns consistent snapshot.
    let s3: ProxySettingsResponse =
        serde_json::from_value(call_ok(&ctrl, methods::PROXY_EVALUATE_SMART_TOGGLE, None).await)
            .expect("decode s3");
    assert_eq!(s3.smart_state.environment, SmartNetworkEnv::External);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn unknown_to_trusted_wifi_keeps_manual_override_and_transient_wifi_keeps_env() {
    let dir = temp_data_dir();
    let ctrl = Arc::new(ProxyController::new(dir.clone(), dir.join("no-mihomo")));

    call_ok(
        &ctrl,
        methods::PROXY_UPDATE_SMART_TOGGLE,
        Some(json!({
            "enabled": true,
            "trustedSsids": ["HomeWifi-5G"],
            "probeOpenclash": false,
            "autoDisableOnLan": true,
            "autoEnableOutsideLan": true
        })),
    )
    .await;

    // User manually overrides while environment is still Unknown.
    ctrl.inner.lock().await.manual_override = true;
    ctrl.on_network_context_changed(NetworkContextSnapshot {
        transport: NetworkTransportKind::Wifi,
        ssid: Some("HomeWifi-5G".to_owned()),
        gateway: Some("192.0.2.1".to_owned()),
        ..NetworkContextSnapshot::default()
    })
    .await;
    assert!(
        ctrl.inner.lock().await.manual_override,
        "Unknown -> TrustedWifi must NOT clear manual_override"
    );

    // Transient Wi-Fi snapshot with ssid=None on same gateway keeps TrustedWifi and manual_override.
    ctrl.on_network_context_changed(NetworkContextSnapshot {
        transport: NetworkTransportKind::Wifi,
        ssid: None,
        gateway: Some("192.0.2.1".to_owned()),
        ..NetworkContextSnapshot::default()
    })
    .await;
    let s: ProxySettingsResponse =
        serde_json::from_value(call_ok(&ctrl, methods::PROXY_GET_SETTINGS, None).await)
            .expect("decode transient settings");
    assert_eq!(s.smart_state.environment, SmartNetworkEnv::TrustedWifi);
    assert_eq!(s.smart_state.current_ssid.as_deref(), Some("HomeWifi-5G"));
    assert!(ctrl.inner.lock().await.manual_override);

    let _ = std::fs::remove_dir_all(&dir);
}
