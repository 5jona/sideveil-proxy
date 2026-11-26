//! Unit tests for advanced config, per-app split-tunneling, and core update status RPCs.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use proxy_core::rpc::{CoreUpdatePhase, CoreUpdateStatusResponse, ProxySettingsResponse, methods};
use proxy_core::state::load_state;
use proxy_core::types::{AppRoutingMode, CoreLogLevel, DnsEnhancedMode, QuicMode, TunStack};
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
async fn settings_rpcs_persist_advanced_config() {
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

    let persisted = load_state(&dir).expect("reload persisted state");
    assert_eq!(persisted.mixed_port, 7899);
    assert_eq!(persisted.advanced.mixed_port, 7899);
    assert_eq!(persisted.advanced.tun_stack, TunStack::System);
    assert_eq!(persisted.advanced.quic_mode, QuicMode::Allow);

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
async fn network_switch_tracks_fingerprint_and_core_update_status_starts_idle() {
    let dir = temp_data_dir();
    let ctrl = Arc::new(ProxyController::new(dir.clone(), dir.join("no-mihomo")));

    ctrl.on_network_context_changed(NetworkContextSnapshot {
        transport: NetworkTransportKind::Wifi,
        ssid: Some("HomeWifi-5G".to_owned()),
        gateway: Some("192.0.2.1".to_owned()),
        ..NetworkContextSnapshot::default()
    })
    .await;
    assert!(ctrl.inner.lock().await.last_network_key.is_some());

    ctrl.on_network_context_changed(NetworkContextSnapshot {
        transport: NetworkTransportKind::Cellular,
        ..NetworkContextSnapshot::default()
    })
    .await;

    let update_status: CoreUpdateStatusResponse =
        serde_json::from_value(call_ok(&ctrl, methods::CORE_GET_UPDATE_STATUS, None).await)
            .expect("decode core update status");
    assert_eq!(update_status.phase, CoreUpdatePhase::Idle);
    assert!(!update_status.info.using_override);
    assert!(!update_status.info.has_backup);

    let _ = std::fs::remove_dir_all(&dir);
}
