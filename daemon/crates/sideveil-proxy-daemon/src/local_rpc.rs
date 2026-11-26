//! Privileged local Unix Domain Socket JSON-RPC 2.0 server (`SO_PEERCRED uid == 0`)
//! and built-in CLI client for KernelSU WebUI (`sideveil-proxy-daemon rpc ...`).

#[cfg(test)]
mod tests;

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use proxy_core::PLUGIN_ID;
use proxy_core::rpc::error_codes;
use serde_json::Value;
use sideveil_plugin_sdk::CancellationToken;
use sideveil_protocol::rpc::{RpcRequest, RpcResponse};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

use crate::controller::ProxyController;

/// Default privileged control socket path shared with KernelSU WebUI CLI calls.
pub(crate) const DEFAULT_CONTROL_SOCKET: &str = "/data/adb/sideveil/run/sideveil-proxy.sock";
const MAX_RPC_LINE_BYTES: usize = 10 * 1024 * 1024;
const CLI_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const CLI_RPC_TIMEOUT: Duration = Duration::from_secs(30);

/// Decodes a standard Base64 UTF-8 string into a JSON [`Value`].
pub(crate) fn decode_base64_json(encoded: &str) -> Result<Value, String> {
    let trimmed = encoded.trim();
    let bytes = BASE64_STANDARD
        .decode(trimmed)
        .map_err(|err| format!("invalid base64 params: {err}"))?;
    let text = String::from_utf8(bytes).map_err(|err| format!("params not valid UTF-8: {err}"))?;
    serde_json::from_str(&text).map_err(|err| format!("params not valid JSON: {err}"))
}

/// Runs the privileged local UDS JSON-RPC 2.0 server until `cancel` is triggered.
pub(crate) async fn run_control_socket_loop(
    socket_path: &Path,
    controller: Arc<ProxyController>,
    cancel: CancellationToken,
) {
    let listener = match bind_privileged_socket(socket_path) {
        Ok(l) => l,
        Err(err) => {
            eprintln!(
                "[{PLUGIN_ID}] failed to bind control socket {}: {err}",
                socket_path.display()
            );
            return;
        }
    };
    eprintln!(
        "[{PLUGIN_ID}] local control socket listening at {}",
        socket_path.display()
    );

    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => break,
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    if !is_root_peer(&stream) {
                        eprintln!("[{PLUGIN_ID}] rejected non-root peer on control socket");
                        continue;
                    }
                    let ctrl = Arc::clone(&controller);
                    let conn_cancel = cancel.child_token();
                    tokio::spawn(async move {
                        handle_connection(stream, ctrl, conn_cancel).await;
                    });
                }
                Err(err) => {
                    eprintln!("[{PLUGIN_ID}] control socket accept error: {err}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }

    drop(listener);
    let _ = std::fs::remove_file(socket_path);
}

/// Executes a single JSON-RPC 2.0 request against the running daemon's control UDS.
pub(crate) async fn run_cli_rpc(
    socket_path: &Path,
    method: &str,
    params: Option<Value>,
) -> Result<String, String> {
    let stream = tokio::time::timeout(CLI_CONNECT_TIMEOUT, UnixStream::connect(socket_path))
        .await
        .map_err(|_| format!("connect timeout on {}", socket_path.display()))?
        .map_err(|err| format!("failed to connect to {}: {err}", socket_path.display()))?;

    let (read_half, mut write_half) = stream.into_split();
    let req = RpcRequest::new("1", method, params);
    let mut payload =
        serde_json::to_string(&req).map_err(|err| format!("failed to encode request: {err}"))?;
    payload.push('\n');

    tokio::time::timeout(CLI_RPC_TIMEOUT, async {
        write_half
            .write_all(payload.as_bytes())
            .await
            .map_err(|err| format!("failed to write request: {err}"))?;
        write_half
            .flush()
            .await
            .map_err(|err| format!("failed to flush request: {err}"))?;
        let mut reader = BufReader::new(read_half);
        let line = read_bounded_line(&mut reader, MAX_RPC_LINE_BYTES)
            .await
            .map_err(|err| format!("failed to read response: {err}"))?
            .ok_or_else(|| "daemon closed control socket without responding".to_owned())?;
        Ok::<String, String>(line)
    })
    .await
    .map_err(|_| {
        format!(
            "RPC '{method}' timed out after {}s",
            CLI_RPC_TIMEOUT.as_secs()
        )
    })?
}

fn bind_privileged_socket(socket_path: &Path) -> io::Result<UnixListener> {
    if let Some(parent) = socket_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
        let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
    }
    match std::fs::remove_file(socket_path) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    let listener = UnixListener::bind(socket_path)?;
    std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn is_root_peer(stream: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;

    let mut cred = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `stream.as_raw_fd()` is a live Unix domain socket descriptor, and `cred` is a
    // valid mutable `libc::ucred` buffer with exact byte size `len` for `SO_PEERCRED`.
    #[allow(unsafe_code)]
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast::<libc::c_void>(),
            &raw mut len,
        )
    };
    if rc != 0 {
        return false;
    }
    #[cfg(test)]
    {
        // SAFETY: `geteuid` is always safe to call and returns the current process effective UID.
        #[allow(unsafe_code)]
        let current_uid = unsafe { libc::geteuid() };
        cred.uid == 0 || cred.uid == current_uid
    }
    #[cfg(not(test))]
    {
        cred.uid == 0
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn is_root_peer(_stream: &UnixStream) -> bool {
    false
}

async fn handle_connection(
    stream: UnixStream,
    controller: Arc<ProxyController>,
    cancel: CancellationToken,
) {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);

    loop {
        let line = tokio::select! {
            biased;
            () = cancel.cancelled() => break,
            res = read_bounded_line(&mut reader, MAX_RPC_LINE_BYTES) => match res {
                Ok(Some(line)) => line,
                Ok(None) => break,
                Err(err) => {
                    let resp = RpcResponse::err("0", error_codes::INVALID_PARAMS, err.to_string());
                    let _ = write_response_line(&mut write_half, &resp).await;
                    break;
                }
            }
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<RpcRequest>(trimmed) {
            Ok(req) => match controller.dispatch_rpc(&req.method, req.params).await {
                Ok(val) => RpcResponse::ok(req.id, val),
                Err(err) => RpcResponse::err(req.id, err.code, err.message),
            },
            Err(err) => RpcResponse::err(
                "0",
                error_codes::INVALID_PARAMS,
                format!("invalid JSON-RPC: {err}"),
            ),
        };
        if write_response_line(&mut write_half, &resp).await.is_err() {
            break;
        }
    }
}

async fn write_response_line<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    resp: &RpcResponse,
) -> io::Result<()> {
    let mut encoded = serde_json::to_string(resp).map_err(io::Error::other)?;
    encoded.push('\n');
    writer.write_all(encoded.as_bytes()).await?;
    writer.flush().await
}

async fn read_bounded_line<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    max_bytes: usize,
) -> io::Result<Option<String>> {
    let mut buf = Vec::new();
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            break;
        }
        let newline = chunk.iter().position(|&b| b == b'\n');
        let take = newline.map_or(chunk.len(), |pos| pos + 1);
        if buf.len().saturating_add(take) > max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("JSON-RPC frame exceeds {max_bytes} byte limit"),
            ));
        }
        buf.extend_from_slice(&chunk[..take]);
        reader.consume(take);
        if newline.is_some() {
            break;
        }
    }
    let text = String::from_utf8(buf)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err.to_string()))?;
    Ok(Some(text.trim_end_matches(['\r', '\n']).to_owned()))
}
