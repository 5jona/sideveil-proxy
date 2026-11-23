//! NDJSON wire envelopes and bounded line framing for SideVeil Hub UDS streams.

use std::io;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

/// Maximum byte size allowed for the initial `UdsHandshakeAck` NDJSON line (64 KiB).
pub(super) const MAX_HANDSHAKE_BYTES: usize = 64 * 1024;
/// Maximum byte size allowed for an inbound JSON-RPC request frame (10 MiB).
pub(super) const MAX_FRAME_BYTES: usize = 10 * 1024 * 1024;

/// Initial registration frame sent by a plugin backend upon connecting to `hub.sock`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "role", rename_all = "camelCase")]
pub(super) enum UdsClientHello {
    /// Registers this UDS connection as the authoritative backend for `plugin_id`.
    #[serde(rename_all = "camelCase")]
    PluginBackend {
        plugin_id: String,
        package_name: Option<String>,
    },
}

/// Handshake acknowledgment returned by SideVeil Hub after receiving [`UdsClientHello`].
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UdsHandshakeAck {
    pub(super) ok: bool,
    #[serde(default)]
    pub(super) error: Option<String>,
}

/// Inbound JSON-RPC 2.0 request envelope forwarded by SideVeil Hub.
#[derive(Debug, Clone, Deserialize)]
pub struct RpcRequest {
    /// Correlation request identifier echoed in [`RpcResponse::id`].
    pub id: String,
    /// Target RPC method name (e.g. `"proxy.getStatus"`).
    pub method: String,
    /// Optional structured JSON parameters object.
    #[serde(default)]
    pub params: Option<Value>,
}

/// JSON-RPC 2.0 error object returned when an RPC invocation fails.
#[derive(Debug, Clone, Serialize)]
pub struct RpcError {
    /// Numeric JSON-RPC 2.0 or domain error code.
    pub code: i32,
    /// Human-readable error message.
    pub message: String,
}

/// Outbound JSON-RPC 2.0 response envelope sent back to SideVeil Hub.
#[derive(Debug, Clone, Serialize)]
pub struct RpcResponse {
    /// Protocol version string (`"2.0"`).
    pub jsonrpc: &'static str,
    /// Correlation request identifier matching [`RpcRequest::id`].
    pub id: String,
    /// Successful response payload (`None` when `error` is populated).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Error payload (`None` when `result` is populated).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl RpcResponse {
    /// Constructs a successful JSON-RPC 2.0 response for `id`.
    pub fn ok(id: String, result: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Constructs a failed JSON-RPC 2.0 response for `id` with `code` and `message`.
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

/// Asynchronous broadcast event frame pushed from the plugin backend to WebUI subscribers.
#[derive(Debug, Clone, Serialize)]
pub struct HostEventEnvelope {
    /// Event topic identifier (e.g. `"proxy.statusChanged"` or `"proxy.groupsUpdated"`).
    pub event: String,
    /// Optional serialized event payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
}

/// Internal frame message emitted by the dedicated UDS reader task.
pub(super) enum InboundFrame {
    Line(String),
    Eof,
    Err(io::Error),
}

/// Spawns a dedicated task reading bounded NDJSON lines from `reader` into an MPSC channel
/// so `tokio::select!` in the session loop stays cancellation-safe.
pub(super) fn spawn_frame_reader(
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

/// Reads a single `\n`-terminated UTF-8 line from `reader`, rejecting frames larger than `max_bytes`.
pub(super) async fn read_bounded_line<R: AsyncBufRead + Unpin>(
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

/// Writes `bytes` to `writer` and flushes the underlying stream.
pub(super) async fn write_all_and_flush(
    writer: &mut tokio::net::unix::OwnedWriteHalf,
    bytes: &[u8],
) -> io::Result<()> {
    writer.write_all(bytes).await?;
    writer.flush().await
}

/// Serializes `value` as a single NDJSON line and flushes it to `writer`.
pub(super) async fn write_json_line<T: Serialize>(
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
