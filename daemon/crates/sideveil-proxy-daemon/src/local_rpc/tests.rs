use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use proxy_core::rpc::{error_codes, methods};
use serde_json::{Value, json};
use sideveil_plugin_sdk::CancellationToken;
use sideveil_protocol::rpc::RpcResponse;

use super::{decode_base64_json, run_cli_rpc, run_control_socket_loop};
use crate::controller::ProxyController;

fn temp_dir() -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "sideveil-local-rpc-test-{}-{id}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn decode_base64_json_parses_valid_and_rejects_malformed() {
    let encoded = BASE64_STANDARD.encode(r#"{"enabled":true,"mode":"rule"}"#);
    let parsed = decode_base64_json(&encoded).expect("valid base64 json");
    assert_eq!(parsed, json!({ "enabled": true, "mode": "rule" }));
    assert!(decode_base64_json("!!!not-base64!!!").is_err());
    let bad_json = BASE64_STANDARD.encode("{not-json");
    assert!(decode_base64_json(&bad_json).is_err());
}

#[tokio::test]
async fn control_uds_dispatches_rpc_roundtrip_and_cleans_up_socket() {
    let dir = temp_dir();
    let sock = dir.join("control.sock");
    let ctrl = Arc::new(ProxyController::new(dir.clone(), dir.join("no-mihomo")));
    let cancel = CancellationToken::new();

    let server = tokio::spawn({
        let s = sock.clone();
        let c = Arc::clone(&ctrl);
        let tok = cancel.clone();
        async move { run_control_socket_loop(&s, c, tok).await }
    });

    for _ in 0..30 {
        if sock.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(sock.exists(), "control socket should be created");

    let raw_status = run_cli_rpc(&sock, methods::PROXY_GET_STATUS, None)
        .await
        .expect("rpc status ok");
    let status_resp: RpcResponse = serde_json::from_str(&raw_status).expect("decode resp");
    assert!(status_resp.error.is_none());
    assert_eq!(
        status_resp
            .result
            .as_ref()
            .and_then(|v| v.get("running"))
            .and_then(Value::as_bool),
        Some(false)
    );

    let raw_unknown = run_cli_rpc(&sock, "nonexistent.method", None)
        .await
        .expect("rpc unknown returns error frame");
    let err_resp: RpcResponse = serde_json::from_str(&raw_unknown).expect("decode err");
    assert_eq!(
        err_resp.error.as_ref().map(|e| e.code),
        Some(error_codes::METHOD_NOT_FOUND)
    );

    cancel.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(3), server).await;
    assert!(!sock.exists(), "control socket should be removed on exit");
    let _ = std::fs::remove_dir_all(&dir);
}
