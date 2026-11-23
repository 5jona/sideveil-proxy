//! Async Unix Domain Socket client for SideVeil Hub (`hub.sock`).
//! Handles `UdsClientHello` handshake with timeout, cancellation-safe bounded NDJSON
//! framing, JSON-RPC 2.0 dispatch, and outbound event push with backoff reset.

mod framing;

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use proxy_core::PLUGIN_ID;
use tokio::io::BufReader;
use tokio::net::UnixStream;
use tokio::sync::{broadcast, mpsc, watch};

pub use self::framing::{HostEventEnvelope, RpcRequest, RpcResponse};
use self::framing::{
    InboundFrame, MAX_HANDSHAKE_BYTES, UdsClientHello, UdsHandshakeAck, read_bounded_line,
    spawn_frame_reader, write_all_and_flush, write_json_line,
};
use crate::controller::ProxyController;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const HEALTHY_SESSION_DURATION: Duration = Duration::from_secs(5);

enum SessionOutcome {
    Shutdown,
    Disconnected { healthy: bool, err: io::Error },
}

/// Supervises the persistent `hub.sock` UDS connection with exponential reconnect backoff
/// (`1s -> 2s -> 4s -> 8s`, resetting to `1s` after any healthy session).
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
