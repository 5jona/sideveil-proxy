//! Async Unix Domain Socket client for SideVeil Hub (`hub.sock`).
//! Handles `UdsClientHello` handshake with timeout, cancellation-safe bounded NDJSON
//! framing, JSON-RPC 2.0 dispatch, and outbound event push with backoff reset.

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use proxy_core::PLUGIN_ID;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::{broadcast, mpsc, watch};

use crate::controller::ProxyController;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const HEALTHY_SESSION_DURATION: Duration = Duration::from_secs(5);
const MAX_HANDSHAKE_BYTES: usize = 64 * 1024;
const MAX_FRAME_BYTES: usize = 10 * 1024 * 1024;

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

enum InboundFrame {
    Line(String),
    Eof,
    Err(io::Error),
}

enum SessionOutcome {
    Shutdown,
    Disconnected { healthy: bool, err: io::Error },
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
            SessionOutcome::Shutdown => break,
            SessionOutcome::Disconnected { healthy, err } => {
                eprintln!("[{PLUGIN_ID}] hub session ended: {err}");
                if healthy {
                    backoff_secs = 1;
                }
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

async fn connect_and_handshake(
    socket_path: &Path,
) -> io::Result<(
    BufReader<tokio::net::unix::OwnedReadHalf>,
    tokio::net::unix::OwnedWriteHalf,
)> {
    let stream = UnixStream::connect(socket_path).await?;
    let (read_half, mut write_half) = stream.into_split();

    let hello = UdsClientHello::PluginBackend {
        plugin_id: PLUGIN_ID.to_owned(),
        package_name: None,
    };
    write_json_line(&mut write_half, &hello).await?;

    let mut reader = BufReader::new(read_half);
    let Some(ack_line) = read_bounded_line(&mut reader, MAX_HANDSHAKE_BYTES).await? else {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "hub closed before handshake ack",
        ));
    };
    let ack: UdsHandshakeAck = serde_json::from_str(ack_line.trim())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if !ack.ok {
        return Err(io::Error::other(
            ack.error.unwrap_or_else(|| "handshake rejected".to_owned()),
        ));
    }
    Ok((reader, write_half))
}

async fn run_session(
    socket_path: &Path,
    controller: Arc<ProxyController>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> SessionOutcome {
    let (reader, mut write_half) =
        match tokio::time::timeout(HANDSHAKE_TIMEOUT, connect_and_handshake(socket_path)).await {
            Ok(Ok(pair)) => pair,
            Ok(Err(err)) => {
                return SessionOutcome::Disconnected {
                    healthy: false,
                    err,
                };
            }
            Err(_) => {
                return SessionOutcome::Disconnected {
                    healthy: false,
                    err: io::Error::new(io::ErrorKind::TimedOut, "hub connect/handshake timed out"),
                };
            }
        };

    let connected_at = Instant::now();
    let mut handled_any_frame = false;
    eprintln!("[{PLUGIN_ID}] connected to SideVeil Hub");

    let mut events_rx = controller.subscribe_events();
    let (reply_tx, mut reply_rx) = mpsc::channel::<String>(64);
    let (mut inbound_rx, reader_task) = spawn_frame_reader(reader);

    let exit_err: Option<io::Error> = loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break None;
                }
            }
            Some(encoded) = reply_rx.recv() => {
                if let Err(err) = write_all_and_flush(&mut write_half, encoded.as_bytes()).await {
                    break Some(err);
                }
            }
            evt = events_rx.recv() => match evt {
                Ok(envelope) => {
                    if let Err(err) = write_json_line(&mut write_half, &envelope).await {
                        break Some(err);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break None,
            },
            frame = inbound_rx.recv() => match frame {
                Some(InboundFrame::Line(line)) => {
                    handled_any_frame |= dispatch_hub_line(&line, &controller, &reply_tx);
                }
                Some(InboundFrame::Eof) | None => {
                    break Some(io::Error::new(io::ErrorKind::UnexpectedEof, "hub disconnected"));
                }
                Some(InboundFrame::Err(err)) => break Some(err),
            },
        }
    };

    reader_task.abort();
    match exit_err {
        None => SessionOutcome::Shutdown,
        Some(err) => SessionOutcome::Disconnected {
            healthy: handled_any_frame || connected_at.elapsed() >= HEALTHY_SESSION_DURATION,
            err,
        },
    }
}

fn spawn_frame_reader(
    mut reader: BufReader<tokio::net::unix::OwnedReadHalf>,
) -> (mpsc::Receiver<InboundFrame>, tokio::task::JoinHandle<()>) {
    let (tx, rx) = mpsc::channel::<InboundFrame>(64);
    let task = tokio::spawn(async move {
        loop {
            match read_bounded_line(&mut reader, MAX_FRAME_BYTES).await {
                Ok(Some(line)) => {
                    if tx.send(InboundFrame::Line(line)).await.is_err() {
                        break;
                    }
                }
                Ok(None) => {
                    let _ = tx.send(InboundFrame::Eof).await;
                    break;
                }
                Err(err) => {
                    let _ = tx.send(InboundFrame::Err(err)).await;
                    break;
                }
            }
        }
    });
    (rx, task)
}

fn dispatch_hub_line(
    line: &str,
    controller: &Arc<ProxyController>,
    reply_tx: &mpsc::Sender<String>,
) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    match serde_json::from_str::<RpcRequest>(trimmed) {
        Ok(req) => {
            let ctrl = Arc::clone(controller);
            let tx = reply_tx.clone();
            tokio::spawn(async move {
                let resp = ctrl.handle_rpc(req).await;
                if let Ok(mut json) = serde_json::to_string(&resp) {
                    json.push('\n');
                    let _ = tx.send(json).await;
                }
            });
            true
        }
        Err(err) => {
            eprintln!(
                "[{PLUGIN_ID}] ignoring malformed hub frame ({} bytes): {err}",
                trimmed.len()
            );
            false
        }
    }
}

async fn read_bounded_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    max_bytes: usize,
) -> io::Result<Option<String>> {
    let mut buf = Vec::new();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            let text = String::from_utf8(buf)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            return Ok(Some(text));
        }

        let newline_pos = available.iter().position(|&b| b == b'\n');
        let consume_len = newline_pos.map_or(available.len(), |pos| pos + 1);
        if buf.len().saturating_add(consume_len) > max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("hub frame exceeds {max_bytes}-byte limit"),
            ));
        }
        buf.extend_from_slice(&available[..consume_len]);
        reader.consume(consume_len);

        if newline_pos.is_some() {
            let text = String::from_utf8(buf)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            return Ok(Some(text));
        }
    }
}

async fn write_all_and_flush(
    writer: &mut tokio::net::unix::OwnedWriteHalf,
    bytes: &[u8],
) -> io::Result<()> {
    writer.write_all(bytes).await?;
    writer.flush().await
}

async fn write_json_line<T: Serialize>(
    writer: &mut tokio::net::unix::OwnedWriteHalf,
    value: &T,
) -> io::Result<()> {
    let mut json =
        serde_json::to_string(value).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    json.push('\n');
    write_all_and_flush(writer, json.as_bytes()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn read_bounded_line_enforces_limit_and_handles_multiple_frames() {
        let mut reader = BufReader::new(&b"{\"ok\":true}\n{\"id\":\"1\"}\n"[..]);
        assert_eq!(
            read_bounded_line(&mut reader, 64).await.expect("line 1"),
            Some("{\"ok\":true}\n".to_owned())
        );
        assert_eq!(
            read_bounded_line(&mut reader, 64).await.expect("line 2"),
            Some("{\"id\":\"1\"}\n".to_owned())
        );
        assert_eq!(read_bounded_line(&mut reader, 64).await.expect("eof"), None);

        let mut oversized = BufReader::new(&b"0123456789abcdef\n"[..]);
        let err = read_bounded_line(&mut oversized, 8)
            .await
            .expect_err("must reject oversized frame");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }
}
