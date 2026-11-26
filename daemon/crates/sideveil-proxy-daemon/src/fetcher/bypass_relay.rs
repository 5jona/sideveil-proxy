//! Ephemeral loopback HTTP/CONNECT relay that marks upstream TCP sockets with
//! `SO_MARK = 0x00200000` (`MIHOMO_BYPASS_MARK`) so subscription recovery requests
//! bypass `sideveil-tun0` even when the currently selected proxy node is dead.

mod dns;
#[cfg(test)]
mod dns_tests;
mod dns_wire;

use std::fmt::Write as _;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use ring::rand::{SecureRandom, SystemRandom};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::sync::oneshot;

use self::dns::resolve_marked;
use crate::routing::MIHOMO_BYPASS_MARK;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Scoped authenticated local HTTP proxy relay whose background accept loop stops on drop.
#[derive(Debug)]
pub(crate) struct BypassRelay {
    addr: SocketAddr,
    auth_token: String,
    stop_tx: Option<oneshot::Sender<()>>,
}

impl BypassRelay {
    /// Starts an authenticated ephemeral loopback relay on `127.0.0.1:0`.
    pub(crate) async fn start() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let auth_token = generate_relay_token()?;
        let expected_auth = Arc::new(format!(
            "Basic {}",
            BASE64_STANDARD.encode(format!("sv:{auth_token}"))
        ));
        let (stop_tx, mut stop_rx) = oneshot::channel::<()>();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    _ = &mut stop_rx => break,
                    accepted = listener.accept() => {
                        let Ok((client, _)) = accepted else { break };
                        let expected = Arc::clone(&expected_auth);
                        tokio::spawn(async move {
                            let _ = handle_client(client, &expected).await;
                        });
                    }
                }
            }
        });

        Ok(Self {
            addr,
            auth_token,
            stop_tx: Some(stop_tx),
        })
    }

    /// Returns the authenticated `http://sv:<token>@127.0.0.1:<port>` proxy URL for `reqwest::Proxy`.
    pub(crate) fn proxy_url(&self) -> String {
        format!("http://sv:{}@{}", self.auth_token, self.addr)
    }

    #[cfg(test)]
    pub(crate) const fn addr(&self) -> SocketAddr {
        self.addr
    }
}

fn generate_relay_token() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| io::Error::other("CSPRNG failure generating bypass relay token"))?;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

impl Drop for BypassRelay {
    fn drop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
    }
}

async fn handle_client(mut client: TcpStream, expected_auth: &str) -> io::Result<()> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    let header_end = tokio::time::timeout(CONNECT_TIMEOUT, async {
        loop {
            let n = client.read(&mut chunk).await?;
            if n == 0 {
                return Ok::<Option<usize>, io::Error>(None);
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(pos) = find_header_end(&buf) {
                return Ok(Some(pos));
            }
            if buf.len() > MAX_HEADER_BYTES {
                return Ok(None);
            }
        }
    })
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "proxy header read timed out"))??;
    let Some(header_end) = header_end else {
        return Ok(());
    };

    let head = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head.split("\r\n");
    let Some(req_line) = lines.next() else {
        return Ok(());
    };
    let header_lines: Vec<&str> = lines.collect();
    if !is_authorized(&header_lines, expected_auth) {
        let _ = client
            .write_all(
                b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"sideveil\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await;
        return Ok(());
    }
    let mut parts = req_line.split_whitespace();
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return Ok(());
    };

    if method.eq_ignore_ascii_case("CONNECT") {
        let Ok(mut upstream) = connect_marked(target).await else {
            let _ = client
                .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                .await;
            return Ok(());
        };
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await?;
        let extra = &buf[header_end + 4..];
        if !extra.is_empty() {
            upstream.write_all(extra).await?;
        }
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
        return Ok(());
    }

    let Some((authority, origin_path)) = split_http_proxy_target(target) else {
        let _ = client
            .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")
            .await;
        return Ok(());
    };
    let Ok(mut upstream) = connect_marked(&authority).await else {
        let _ = client
            .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
            .await;
        return Ok(());
    };

    let mut rewritten = format!("{method} {origin_path} {version}\r\n");
    for line in header_lines {
        let lower = line.to_ascii_lowercase();
        if line.is_empty()
            || lower.starts_with("proxy-connection:")
            || lower.starts_with("proxy-authorization:")
        {
            continue;
        }
        rewritten.push_str(line);
        rewritten.push_str("\r\n");
    }
    rewritten.push_str("\r\n");
    upstream.write_all(rewritten.as_bytes()).await?;
    let extra = &buf[header_end + 4..];
    if !extra.is_empty() {
        upstream.write_all(extra).await?;
    }
    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    Ok(())
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn is_authorized(header_lines: &[&str], expected_auth: &str) -> bool {
    header_lines.iter().any(|line| {
        line.split_once(':').is_some_and(|(name, value)| {
            name.trim().eq_ignore_ascii_case("proxy-authorization")
                && ct_eq(value.trim().as_bytes(), expected_auth.as_bytes())
        })
    })
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn split_http_proxy_target(target: &str) -> Option<(String, String)> {
    let rest = target.strip_prefix("http://")?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if host_port.is_empty() {
        return None;
    }
    let authority = if host_port.starts_with('[') {
        if host_port.contains("]:") {
            host_port.to_owned()
        } else {
            format!("{host_port}:80")
        }
    } else if host_port.contains(':') {
        host_port.to_owned()
    } else {
        format!("{host_port}:80")
    };
    Some((authority, path.to_owned()))
}

async fn connect_marked(authority: &str) -> io::Result<TcpStream> {
    let addrs = tokio::time::timeout(CONNECT_TIMEOUT, resolve_marked(authority))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "DNS lookup timed out"))??;

    let mut last_err = io::Error::other("no resolved addresses");
    for addr in addrs {
        let socket = if addr.is_ipv4() {
            TcpSocket::new_v4()?
        } else {
            TcpSocket::new_v6()?
        };
        apply_bypass_mark(&socket);
        match tokio::time::timeout(CONNECT_TIMEOUT, socket.connect(addr)).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(err)) => last_err = err,
            Err(_) => last_err = io::Error::new(io::ErrorKind::TimedOut, "connect timed out"),
        }
    }
    Err(last_err)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn apply_bypass_mark(socket: &TcpSocket) {
    use std::os::fd::AsRawFd;
    apply_bypass_mark_fd(socket.as_raw_fd());
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) fn apply_bypass_mark_fd(fd: std::os::fd::RawFd) {
    let mark: libc::c_int = MIHOMO_BYPASS_MARK.cast_signed();
    // SAFETY: `fd` is a live socket descriptor owned by the caller, and `mark` is a valid
    // `c_int` with exact size `size_of::<c_int>()` for `SOL_SOCKET` / `SO_MARK`.
    #[allow(unsafe_code)]
    unsafe {
        let _ = libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_MARK,
            (&raw const mark).cast::<libc::c_void>(),
            std::mem::size_of::<libc::c_int>() as libc::socklen_t,
        );
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn apply_bypass_mark(_socket: &TcpSocket) {}
