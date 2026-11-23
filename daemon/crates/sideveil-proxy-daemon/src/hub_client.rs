//! Async Unix Domain Socket client for SideVeil Hub (`hub.sock`) powered by `sideveil-plugin-sdk`.
//!
//! Bridges inbound JSON-RPC 2.0 calls into [`ProxyController`] and forwards controller broadcast
//! events (`proxy.statusChanged`, `proxy.groupsUpdated`) over the SDK's reliable outbound queue.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use proxy_core::PLUGIN_ID;
use serde_json::Value;
use sideveil_plugin_sdk::{
    CancellationToken, PluginBackendConfig, PluginBackendHandle, PluginBackendRunner,
    PluginRpcContext, PluginRpcError, PluginRpcHandler, SdkError,
};
use sideveil_protocol::rpc::{HostEventEnvelope, RpcRequest, events as hub_events};
use sideveil_protocol::sensor::NetworkContextSnapshot;
use tokio::sync::broadcast;

use crate::controller::ProxyController;

const MAX_FRAME_BYTES: usize = 10 * 1024 * 1024;
const MIN_RECONNECT_BACKOFF: Duration = Duration::from_secs(1);
const MAX_RECONNECT_BACKOFF: Duration = Duration::from_secs(8);

#[derive(Debug, Clone)]
struct ProxyHubHandler {
    controller: Arc<ProxyController>,
}

impl PluginRpcHandler for ProxyHubHandler {
    async fn handle_rpc(
        &self,
        req: RpcRequest,
        _ctx: PluginRpcContext,
    ) -> Result<Value, PluginRpcError> {
        self.controller.dispatch_rpc(&req.method, req.params).await
    }

    async fn on_system_event(&self, event: String, payload: Value, _ctx: PluginRpcContext) {
        if event == hub_events::NETWORK_CONTEXT_CHANGED {
            match serde_json::from_value::<NetworkContextSnapshot>(payload) {
                Ok(snapshot) => self.controller.on_network_context_changed(snapshot).await,
                Err(err) => {
                    eprintln!(
                        "[{PLUGIN_ID}] ignoring malformed network.contextChanged payload: {err}"
                    );
                }
            }
        }
    }

    async fn on_connected(&self, _ctx: PluginRpcContext) {
        eprintln!("[{PLUGIN_ID}] connected to SideVeil Hub");
    }

    async fn on_disconnected(&self, _plugin_id: String) {
        eprintln!("[{PLUGIN_ID}] hub session disconnected");
    }
}

/// Supervises the persistent `hub.sock` UDS session until `cancel` is triggered.
pub(crate) async fn run_hub_loop(
    socket_path: &Path,
    controller: Arc<ProxyController>,
    cancel: CancellationToken,
) {
    let config = PluginBackendConfig::new(PLUGIN_ID)
        .with_socket_path(socket_path)
        .with_backoff(MIN_RECONNECT_BACKOFF, MAX_RECONNECT_BACKOFF)
        .with_max_frame_bytes(MAX_FRAME_BYTES);

    let (handle, runner) = match PluginBackendRunner::new(config, cancel.clone()) {
        Ok(pair) => pair,
        Err(err) => {
            eprintln!("[{PLUGIN_ID}] invalid hub backend config: {err}");
            return;
        }
    };

    let events_rx = controller.subscribe_events();
    let forward_cancel = cancel.child_token();
    let forward_task = tokio::spawn(forward_controller_events(
        events_rx,
        handle,
        forward_cancel.clone(),
    ));

    let handler = ProxyHubHandler { controller };
    if let Err(err) = runner.run(handler).await {
        eprintln!("[{PLUGIN_ID}] hub session loop exited with error: {err}");
    }

    forward_cancel.cancel();
    let _ = forward_task.await;
}

async fn forward_controller_events(
    mut events_rx: broadcast::Receiver<HostEventEnvelope>,
    handle: PluginBackendHandle,
    cancel: CancellationToken,
) {
    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => break,
            evt = events_rx.recv() => match evt {
                Ok(envelope) => {
                    if !handle.is_connected() {
                        continue;
                    }
                    if let Err(err) = handle
                        .emit_event(envelope.event, envelope.payload, false)
                        .await
                    {
                        if !cancel.is_cancelled() {
                            eprintln!("[{PLUGIN_ID}] failed to emit hub event: {err}");
                        }
                        if matches!(err, SdkError::Cancelled | SdkError::ChannelClosed) {
                            break;
                        }
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use proxy_core::rpc::{error_codes, events, methods};
    use serde_json::json;
    use sideveil_protocol::rpc::RpcResponse;
    use sideveil_protocol::uds::{BackendOutboundFrame, UdsClientHello, UdsHandshakeAck};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixListener;
    use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};

    use super::*;

    const SAMPLE_YAML: &str = r#"
proxies:
  - { name: "Node-1", type: vless, server: s1.example.invalid, port: 443 }
proxy-groups:
  - { name: "Main", type: select, proxies: ["Node-1", DIRECT] }
"#;

    fn temp_test_dir() -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "sideveil-proxy-hub-sdk-test-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    async fn read_wire_json<T: serde::de::DeserializeOwned>(
        reader: &mut BufReader<OwnedReadHalf>,
    ) -> T {
        let mut line = String::new();
        let n = tokio::time::timeout(Duration::from_secs(3), reader.read_line(&mut line))
            .await
            .expect("read timeout")
            .expect("read line");
        assert!(n > 0, "unexpected EOF on mock hub socket");
        serde_json::from_str(line.trim()).expect("decode wire JSON")
    }

    async fn write_wire_json<T: serde::Serialize>(writer: &mut OwnedWriteHalf, value: &T) {
        let mut line = serde_json::to_string(value).expect("encode wire JSON");
        line.push('\n');
        writer.write_all(line.as_bytes()).await.expect("write line");
        writer.flush().await.expect("flush line");
    }

    #[tokio::test]
    async fn hub_loop_handshakes_dispatches_rpcs_pushes_events_and_cancels_cleanly() {
        let dir = temp_test_dir();
        let sock_path = dir.join("hub.sock");
        let listener = UnixListener::bind(&sock_path).expect("bind mock hub socket");

        let ctrl = Arc::new(ProxyController::new(dir.clone(), dir.join("no-mihomo")));
        let cancel = CancellationToken::new();
        let loop_task = tokio::spawn({
            let sock = sock_path.clone();
            let c = Arc::clone(&ctrl);
            let tok = cancel.clone();
            async move { run_hub_loop(&sock, c, tok).await }
        });

        let (stream, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
            .await
            .expect("accept timeout")
            .expect("accept stream");
        let (read_half, mut writer) = stream.into_split();
        let mut reader = BufReader::new(read_half);

        let hello: UdsClientHello = read_wire_json(&mut reader).await;
        assert_eq!(
            hello,
            UdsClientHello::PluginBackend {
                plugin_id: PLUGIN_ID.to_owned(),
                package_name: None,
            }
        );

        let ack = UdsHandshakeAck {
            ok: true,
            error: None,
        };
        write_wire_json(&mut writer, &ack).await;

        let import_rpc = BackendOutboundFrame::Rpc(RpcRequest::new(
            "req-1",
            methods::SUBSCRIPTION_IMPORT,
            Some(json!({ "name": "Demo", "rawYaml": SAMPLE_YAML })),
        ));
        write_wire_json(&mut writer, &import_rpc).await;

        let (mut saw_rpc_ok, mut saw_groups_event) = (false, false);
        for _ in 0..2 {
            let frame: Value = read_wire_json(&mut reader).await;
            if frame.get("id").is_some() {
                let resp: RpcResponse = serde_json::from_value(frame).expect("decode rpc resp");
                assert_eq!(resp.id, "req-1");
                assert!(resp.result.is_some() && resp.error.is_none());
                saw_rpc_ok = true;
            } else {
                assert_eq!(
                    frame.get("event").and_then(Value::as_str),
                    Some(events::GROUPS_UPDATED)
                );
                assert_eq!(frame.get("ephemeral").and_then(Value::as_bool), Some(false));
                saw_groups_event = true;
            }
        }
        assert!(saw_rpc_ok && saw_groups_event);

        let unknown_rpc =
            BackendOutboundFrame::Rpc(RpcRequest::new("req-2", "unknown.method", None));
        write_wire_json(&mut writer, &unknown_rpc).await;

        let err_resp: RpcResponse = read_wire_json(&mut reader).await;
        assert_eq!(err_resp.id, "req-2");
        assert_eq!(
            err_resp.error.as_ref().map(|e| e.code),
            Some(error_codes::METHOD_NOT_FOUND)
        );

        // Broadcast network.contextChanged and confirm controller updates smart toggle state.
        let net_evt = BackendOutboundFrame::SystemEvent {
            event: hub_events::NETWORK_CONTEXT_CHANGED.to_owned(),
            payload: json!({ "transport": "cellular", "validated": true }),
        };
        write_wire_json(&mut writer, &net_evt).await;
        let get_settings =
            BackendOutboundFrame::Rpc(RpcRequest::new("req-3", methods::PROXY_GET_SETTINGS, None));
        write_wire_json(&mut writer, &get_settings).await;
        let settings_resp: RpcResponse = read_wire_json(&mut reader).await;
        assert_eq!(settings_resp.id, "req-3");
        assert_eq!(
            settings_resp
                .result
                .as_ref()
                .and_then(|v| v.pointer("/smartState/environment"))
                .and_then(Value::as_str),
            Some("external")
        );

        cancel.cancel();
        tokio::time::timeout(Duration::from_secs(3), loop_task)
            .await
            .expect("shutdown timeout")
            .expect("loop join");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
