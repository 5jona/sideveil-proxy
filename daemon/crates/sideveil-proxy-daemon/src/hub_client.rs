//! Async Unix Domain Socket client for SideVeil Hub (`hub.sock`).
//! Handles `UdsClientHello` handshake, JSON-RPC 2.0 request/response dispatch,
//! and outbound event push with automatic reconnect.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use proxy_core::PLUGIN_ID;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::{broadcast, watch};

use crate::controller::ProxyController;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "role", rename_all = "camelCase")]
enum UdsClientHello {
    #[serde(rename_all = "camelCase")]
    PluginBackend {
        plugin_id: String,
        package_name: Option<String>,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UdsHandshakeAck {
    ok: bool,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RpcRequest {
    pub id: String,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RpcResponse {
    pub jsonrpc: &'static str,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl RpcResponse {
    pub fn ok(id: String, result: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: String, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(RpcError {
                code,
                message: message.into(),
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HostEventEnvelope {
    pub event: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
}

pub async fn run_hub_loop(
    socket_path: &Path,
    controller: Arc<ProxyController>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let mut backoff_secs = 1u64;
    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        match run_session(socket_path, Arc::clone(&controller), shutdown_rx.clone()).await {
            Ok(()) => break,
            Err(err) => {
                eprintln!("[{PLUGIN_ID}] hub session ended: {err}");
            }
        }
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {
                backoff_secs = (backoff_secs * 2).min(8);
            }
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
        }
    }
}

async fn run_session(
    socket_path: &Path,
    controller: Arc<ProxyController>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> std::io::Result<()> {
    let stream = UnixStream::connect(socket_path).await?;
    let (read_half, mut write_half) = stream.into_split();

    let hello = UdsClientHello::PluginBackend {
        plugin_id: PLUGIN_ID.to_owned(),
        package_name: None,
    };
    write_json_line(&mut write_half, &hello).await?;

    let mut reader = BufReader::new(read_half);
    let mut ack_line = String::new();
    let n = reader.read_line(&mut ack_line).await?;
    if n == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "hub closed before handshake ack",
        ));
    }
    let ack: UdsHandshakeAck = serde_json::from_str(ack_line.trim())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    if !ack.ok {
        return Err(std::io::Error::other(
            ack.error.unwrap_or_else(|| "handshake rejected".to_owned()),
        ));
    }

    eprintln!("[{PLUGIN_ID}] connected to SideVeil Hub");
    let mut events_rx = controller.subscribe_events();
    let (reply_tx, mut reply_rx) = tokio::sync::mpsc::channel::<String>(64);

    let mut line = String::new();
    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    return Ok(());
                }
            }
            Some(encoded) = reply_rx.recv() => {
                write_half.write_all(encoded.as_bytes()).await?;
                write_half.flush().await?;
            }
            evt = events_rx.recv() => {
                match evt {
                    Ok(envelope) => {
                        write_json_line(&mut write_half, &envelope).await?;
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                }
            }
            read_res = reader.read_line(&mut line) => {
                let bytes = read_res?;
                if bytes == 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "hub disconnected",
                    ));
                }
                let trimmed = line.trim();
                if !trimmed.is_empty()
                    && let Ok(req) = serde_json::from_str::<RpcRequest>(trimmed)
                {
                    let ctrl = Arc::clone(&controller);
                    let tx = reply_tx.clone();
                    tokio::spawn(async move {
                        let resp = ctrl.handle_rpc(req).await;
                        if let Ok(mut json) = serde_json::to_string(&resp) {
                            json.push('\n');
                            let _ = tx.send(json).await;
                        }
                    });
                }
                line.clear();
            }
        }
    }
}

async fn write_json_line<T: Serialize>(
    writer: &mut tokio::net::unix::OwnedWriteHalf,
    value: &T,
) -> std::io::Result<()> {
    let mut json = serde_json::to_string(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    json.push('\n');
    writer.write_all(json.as_bytes()).await?;
    writer.flush().await
}
