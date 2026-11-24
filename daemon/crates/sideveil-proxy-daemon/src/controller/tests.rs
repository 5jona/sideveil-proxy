//! Unit tests for `ProxyController` lifecycle, offline preview, node selection, and subscription switching.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use proxy_core::DEFAULT_DELAY_TEST_URL;
use proxy_core::rpc::{NodesListResponse, SubscriptionImportResponse, events, methods};
use proxy_core::state::load_state;
use serde_json::{Value, json};

use super::ProxyController;
use super::lifecycle::generate_ephemeral_secret;
use super::nodes::{MAX_DELAY_TIMEOUT_MS, MIN_DELAY_TIMEOUT_MS, resolve_delay_probe_args};
use sideveil_protocol::rpc::RpcRequest;

const SUB_A_YAML: &str = r#"
proxies:
  - { name: "Node-A1", type: anytls, server: a1.example.invalid, port: 443 }
  - { name: "Node-A2", type: hysteria2, server: a2.example.invalid, port: 8443 }
proxy-groups:
  - { name: "Zeta-Main", type: select, proxies: ["Node-A1", "Node-A2", DIRECT] }
  - { name: "Alpha-Auto", type: url-test, proxies: ["Node-A1", "Node-A2"] }
"#;

const SUB_B_YAML: &str = r#"
proxies:
  - { name: "Node-B1", type: vless, server: b1.example.invalid, port: 443 }
proxy-groups:
  - { name: "Beta-Main", type: select, proxies: ["Node-B1", DIRECT] }
"#;

fn temp_data_dir() -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "sideveil-proxy-daemon-ctrl-test-{}-{id}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn rpc_req(id: u64, method: &str, params: Option<Value>) -> RpcRequest {
    RpcRequest::new(id.to_string(), method, params)
}

async fn call_ok(ctrl: &Arc<ProxyController>, method: &str, params: Option<Value>) -> Value {
    ctrl.handle_rpc(rpc_req(1, method, params))
        .await
        .result
        .expect(method)
}

async fn import_sub(ctrl: &Arc<ProxyController>, name: &str, yaml: &str) -> String {
    let val = call_ok(
        ctrl,
        methods::SUBSCRIPTION_IMPORT,
        Some(json!({ "name": name, "rawYaml": yaml })),
    )
    .await;
    let resp: SubscriptionImportResponse = serde_json::from_value(val).expect("decode import");
    resp.subscription.id
}

#[test]
fn ephemeral_secret_reads_csprng_and_produces_unique_hex() {
    let s1 = generate_ephemeral_secret().expect("secret 1");
    let s2 = generate_ephemeral_secret().expect("secret 2");
    assert!(s1.starts_with("sv-"));
    assert_eq!(s1.len(), 3 + 48);
    assert!(s1[3..].bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(s1, s2);
}

#[tokio::test]
async fn stale_unexpected_exit_generation_is_strict_noop() {
    let dir = temp_data_dir();
    let ctrl = Arc::new(ProxyController::new(dir.clone(), dir.join("no-mihomo")));
    ctrl.on_unexpected_exit(42, "stale crash".to_owned()).await;
    let status = ctrl.get_status().await;
    assert!(!status.fallback_active);
    assert!(status.last_error.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn offline_preview_and_selection_persist_without_broadcast() {
    let data_dir = temp_data_dir();
    let ctrl = Arc::new(ProxyController::new(
        data_dir.clone(),
        data_dir.join("missing-mihomo"),
    ));
    let mut rx = ctrl.subscribe_events();

    let empty: NodesListResponse = serde_json::from_value(
        ctrl.handle_rpc(rpc_req(1, methods::NODES_LIST, None))
            .await
            .result
            .expect("empty nodes list"),
    )
    .expect("decode empty");
    assert_eq!(empty.groups, Vec::new());
    assert!(!empty.live);

    let err_resp = ctrl
        .handle_rpc(rpc_req(
            2,
            methods::NODES_SELECT,
            Some(json!({ "group": "Zeta-Main", "node": "Node-A2" })),
        ))
        .await;
    assert_eq!(
        err_resp.error.as_ref().map(|e| e.code),
        Some(proxy_core::rpc::error_codes::NO_ACTIVE_SUBSCRIPTION)
    );

    let _primary_id = import_sub(&ctrl, "Sub-A", SUB_A_YAML).await;
    let ev = rx.try_recv().expect("groups event after import");
    assert_eq!(ev.event, events::GROUPS_UPDATED);
    let payload: NodesListResponse =
        serde_json::from_value(ev.payload.expect("payload")).expect("decode payload");
    assert!(!payload.live);
    assert_eq!(payload.groups[0].name, "Zeta-Main");
    assert_eq!(payload.groups[1].name, "Alpha-Auto");

    let sel = ctrl
        .handle_rpc(rpc_req(
            3,
            methods::NODES_SELECT,
            Some(json!({ "group": "Zeta-Main", "node": "Node-A2" })),
        ))
        .await
        .result
        .expect("offline select");
    assert_eq!(sel["selected"], "Node-A2");
    assert!(rx.try_recv().is_err());

    let persisted = load_state(&data_dir).expect("load state");
    assert_eq!(
        persisted
            .selected_nodes
            .get("Zeta-Main")
            .map(String::as_str),
        Some("Node-A2")
    );

    let listed: NodesListResponse = serde_json::from_value(
        ctrl.handle_rpc(rpc_req(4, methods::NODES_LIST, None))
            .await
            .result
            .expect("nodes list"),
    )
    .expect("decode list");
    assert!(!listed.live);
    assert_eq!(listed.groups[0].selected, "Node-A2");
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[tokio::test]
async fn subscription_switch_and_delete_reset_saved_selection() {
    let data_dir = temp_data_dir();
    let ctrl = Arc::new(ProxyController::new(
        data_dir.clone(),
        data_dir.join("missing-mihomo"),
    ));
    let mut rx = ctrl.subscribe_events();

    let primary_id = import_sub(&ctrl, "Sub-A", SUB_A_YAML).await;
    let _ = rx.try_recv();
    call_ok(
        &ctrl,
        methods::NODES_SELECT,
        Some(json!({ "group": "Zeta-Main", "node": "Node-A2" })),
    )
    .await;

    let secondary_id = import_sub(&ctrl, "Sub-B", SUB_B_YAML).await;
    let _ = rx.try_recv();

    call_ok(
        &ctrl,
        methods::SUBSCRIPTION_SELECT,
        Some(json!({ "id": secondary_id })),
    )
    .await;
    assert!(
        load_state(&data_dir)
            .expect("state")
            .selected_nodes
            .is_empty()
    );
    assert_eq!(
        rx.try_recv().expect("status event").event,
        events::STATUS_CHANGED
    );
    let switched = rx.try_recv().expect("groups event");
    assert_eq!(switched.event, events::GROUPS_UPDATED);
    let switched_groups: NodesListResponse =
        serde_json::from_value(switched.payload.expect("payload")).expect("decode");
    assert!(!switched_groups.live);
    assert_eq!(switched_groups.groups[0].name, "Beta-Main");

    call_ok(
        &ctrl,
        methods::NODES_SELECT,
        Some(json!({ "group": "Beta-Main", "node": "DIRECT" })),
    )
    .await;
    call_ok(
        &ctrl,
        methods::SUBSCRIPTION_DELETE,
        Some(json!({ "id": secondary_id })),
    )
    .await;

    let after_del = load_state(&data_dir).expect("state after delete");
    assert_eq!(
        after_del.active_subscription_id.as_deref(),
        Some(primary_id.as_str())
    );
    assert!(after_del.selected_nodes.is_empty());
    assert_eq!(
        rx.try_recv().expect("status event after delete").event,
        events::STATUS_CHANGED
    );
    let ev_del = rx.try_recv().expect("groups event after delete");
    assert_eq!(ev_del.event, events::GROUPS_UPDATED);
    let a_groups: NodesListResponse =
        serde_json::from_value(ev_del.payload.expect("payload")).expect("decode");
    assert_eq!(a_groups.groups[0].name, "Zeta-Main");
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn delay_probe_args_clamp_timeout_and_validate_url() {
    assert_eq!(
        resolve_delay_probe_args(None, Some(10)).expect("min clamp"),
        (DEFAULT_DELAY_TEST_URL, MIN_DELAY_TIMEOUT_MS)
    );
    assert_eq!(
        resolve_delay_probe_args(Some("https://probe.example.invalid/204"), Some(99_000))
            .expect("max clamp"),
        ("https://probe.example.invalid/204", MAX_DELAY_TIMEOUT_MS)
    );
    assert!(resolve_delay_probe_args(Some("file:///etc/passwd"), None).is_err());
}

#[tokio::test]
async fn global_mode_exposes_global_group_and_update_subscription_edits_metadata() {
    let data_dir = temp_data_dir();
    let ctrl = Arc::new(ProxyController::new(
        data_dir.clone(),
        data_dir.join("missing-mihomo"),
    ));

    let sub_id = import_sub(&ctrl, "Initial-Sub", SUB_A_YAML).await;

    // Switching to Global mode prepends the GLOBAL selector group.
    call_ok(
        &ctrl,
        methods::PROXY_SET_MODE,
        Some(json!({ "mode": "global" })),
    )
    .await;
    let listed: NodesListResponse =
        serde_json::from_value(call_ok(&ctrl, methods::NODES_LIST, None).await)
            .expect("decode global nodes");
    assert_eq!(listed.groups[0].name, "GLOBAL");
    assert!(listed.groups[0].selectable);

    // proxy.updateSubscription renames and attaches a validated remote URL.
    let updated = call_ok(
        &ctrl,
        methods::PROXY_UPDATE_SUBSCRIPTION,
        Some(json!({
            "id": sub_id,
            "name": "Renamed-Sub",
            "url": "https://sub.example.invalid/api/sub?token=secret"
        })),
    )
    .await;
    assert_eq!(updated["subscription"]["name"], "Renamed-Sub");
    assert_eq!(
        updated["subscription"]["displayUrl"],
        "https://sub.example.invalid"
    );
    assert_eq!(updated["subscription"]["hasRemoteUrl"], true);

    // Offline telemetry RPCs return safe empty snapshots.
    let traffic = call_ok(&ctrl, methods::PROXY_GET_TRAFFIC, None).await;
    assert_eq!(traffic["activeConnections"], 0);
    let conns = call_ok(&ctrl, methods::PROXY_LIST_CONNECTIONS, None).await;
    assert_eq!(conns["totalCount"], 0);
    let closed = call_ok(&ctrl, methods::PROXY_CLOSE_CONNECTIONS, None).await;
    assert_eq!(closed["closed"], false);

    let _ = std::fs::remove_dir_all(&data_dir);
}
