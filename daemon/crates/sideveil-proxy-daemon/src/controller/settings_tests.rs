//! Unit tests for advanced config, per-app split-tunneling, and core update status RPCs.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use proxy_core::rpc::{CoreUpdatePhase, CoreUpdateStatusResponse, ProxySettingsResponse, methods};
use proxy_core::state::{load_state, save_subscription_yaml};
use proxy_core::types::{AppRoutingMode, CoreLogLevel, DnsEnhancedMode, QuicMode, TunStack};
use serde_json::{Value, json};
use sideveil_protocol::rpc::RpcRequest;
use sideveil_protocol::sensor::{NetworkContextSnapshot, NetworkTransportKind};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::ProxyController;
use crate::mihomo_api::MihomoApiClient;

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

#[tokio::test]
async fn group_order_cache_hits_and_invalidates_on_yaml_update() {
    let dir = temp_data_dir();
    let ctrl = Arc::new(ProxyController::new(dir.clone(), dir.join("no-mihomo")));
    let yaml_v1 = "proxies:\n  - { name: NodeA, type: ss, server: 198.51.100.1, port: 443, cipher: aes-128-gcm, password: p }\nproxy-groups:\n  - { name: Group-One, type: select, proxies: [NodeA] }\n  - { name: Group-Two, type: select, proxies: [NodeA] }\n";
    let imported = call_ok(
        &ctrl,
        methods::SUBSCRIPTION_IMPORT,
        Some(json!({ "name": "CacheSub", "rawYaml": yaml_v1 })),
    )
    .await;
    let sub_id = imported["subscription"]["id"]
        .as_str()
        .expect("sub id")
        .to_owned();

    let order1 = ctrl.load_group_order(Some(sub_id.clone())).await;
    assert_eq!(order1, vec!["Group-One", "Group-Two"]);
    assert!(ctrl.inner.lock().await.group_order_cache.is_some());

    // Second call with unchanged file hits cache and returns identical order.
    let order2 = ctrl.load_group_order(Some(sub_id.clone())).await;
    assert_eq!(order2, order1);

    // Updating the YAML on disk invalidates the cached order via len/mtime mismatch.
    let yaml_v2 = "proxies:\n  - { name: NodeA, type: ss, server: 198.51.100.1, port: 443, cipher: aes-128-gcm, password: p }\nproxy-groups:\n  - { name: Group-Beta, type: select, proxies: [NodeA] }\n  - { name: Group-Alpha, type: select, proxies: [NodeA] }\n";
    save_subscription_yaml(&dir, &sub_id, yaml_v2).expect("overwrite yaml");
    let order3 = ctrl.load_group_order(Some(sub_id)).await;
    assert_eq!(order3, vec!["Group-Beta", "Group-Alpha"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn connections_cache_coalesces_concurrent_and_short_window_calls() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock mihomo");
    let addr = listener.local_addr().expect("local addr").to_string();
    let get_hits = Arc::new(AtomicUsize::new(0));
    let get_hits_srv = Arc::clone(&get_hits);

    let server = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let hits = Arc::clone(&get_hits_srv);
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let resp = if req.starts_with("GET /connections") {
                    hits.fetch_add(1, Ordering::SeqCst);
                    let body = r#"{"downloadTotal":2048,"uploadTotal":512,"connections":[]}"#;
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                } else {
                    "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_owned()
                };
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let dir = temp_data_dir();
    let ctrl = Arc::new(ProxyController::new(dir.clone(), dir.join("no-mihomo")));
    let client = MihomoApiClient::new(&addr, "secret".to_owned()).expect("api client");
    {
        let mut g = ctrl.inner.lock().await;
        g.api = Some(client);
        g.proc_generation = Some(1);
    }

    let (traffic, conns) = tokio::join!(
        call_ok(&ctrl, methods::PROXY_GET_TRAFFIC, None),
        call_ok(&ctrl, methods::PROXY_LIST_CONNECTIONS, None),
    );
    assert_eq!(traffic["downTotal"], 2048);
    assert_eq!(conns["downloadTotal"], 2048);
    assert_eq!(get_hits.load(Ordering::SeqCst), 1);

    // Explicit close invalidates the short-window snapshot cache.
    call_ok(&ctrl, methods::PROXY_CLOSE_CONNECTIONS, None).await;
    let _ = call_ok(&ctrl, methods::PROXY_GET_TRAFFIC, None).await;
    assert_eq!(get_hits.load(Ordering::SeqCst), 2);

    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
