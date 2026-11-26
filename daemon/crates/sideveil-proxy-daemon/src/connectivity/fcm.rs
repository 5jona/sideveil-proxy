//! End-to-end TLS ClientHello reachability probe for Google FCM (`mtalk.google.com:5228`).
//!
//! Mihomo's `mixed-port` HTTP `CONNECT` replies `HTTP/1.1 200` optimistically before
//! dialing upstream so it can sniff the first payload packet. Sending a minimal
//! standards-compliant TLS 1.2 ClientHello (SNI `mtalk.google.com`) and validating
//! the remote TLS ServerHello / Alert record forces a real upstream dial and measures
//! true end-to-end latency.

use std::io;
use std::time::{Duration, Instant};

use ring::rand::{SecureRandom, SystemRandom};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::elapsed_ms;

/// FCM push server hostname used for TLS SNI.
pub(crate) const FCM_HOST: &str = "mtalk.google.com";

/// FCM push channel `host:port` target.
pub(crate) const FCM_TARGET: &str = "mtalk.google.com:5228";

/// Default bounded timeout for the end-to-end FCM TLS handshake probe.
pub(crate) const FCM_PROBE_TIMEOUT: Duration = Duration::from_secs(4);

const MAX_CONNECT_HEADER_BYTES: usize = 4_096;
const MAX_TLS_RECORD_LEN: u16 = 18_432;
const TLS_CONTENT_ALERT: u8 = 0x15;
const TLS_CONTENT_HANDSHAKE: u8 = 0x16;
const TLS_HANDSHAKE_SERVER_HELLO: u8 = 0x02;

/// Classified TLS record kind accepted from a remote TLS peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TlsResponseKind {
    Handshake,
    Alert,
}

/// Failure outcome from [`probe_fcm_over_proxy`] or [`probe_fcm_direct`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FcmProbeFailure {
    Timeout { latency_ms: u64 },
    Failed { latency_ms: u64, detail: String },
}

/// Probes `mtalk.google.com:5228` through the local HTTP proxy (`127.0.0.1:{mixed_port}`)
/// using `CONNECT` followed by a real TLS ClientHello -> ServerHello exchange.
pub(crate) async fn probe_fcm_over_proxy(
    mixed_port: u16,
    timeout: Duration,
) -> Result<u64, FcmProbeFailure> {
    let start = Instant::now();
    let probe = async {
        let mut stream = TcpStream::connect(("127.0.0.1", mixed_port)).await?;
        let req = format!("CONNECT {FCM_TARGET} HTTP/1.1\r\nHost: {FCM_TARGET}\r\n\r\n");
        stream.write_all(req.as_bytes()).await?;
        let leftover = read_http_connect_headers(&mut stream).await?;
        perform_tls_client_hello_probe(&mut stream, FCM_HOST, &leftover).await
    };
    finish_probe(start, timeout, probe).await
}

/// Probes `mtalk.google.com:5228` directly with a real TLS ClientHello -> ServerHello exchange.
pub(crate) async fn probe_fcm_direct(timeout: Duration) -> Result<u64, FcmProbeFailure> {
    let start = Instant::now();
    let probe = async {
        let mut stream = TcpStream::connect(FCM_TARGET).await?;
        perform_tls_client_hello_probe(&mut stream, FCM_HOST, &[]).await
    };
    finish_probe(start, timeout, probe).await
}

async fn finish_probe<F>(start: Instant, timeout: Duration, fut: F) -> Result<u64, FcmProbeFailure>
where
    F: std::future::Future<Output = io::Result<()>>,
{
    match tokio::time::timeout(timeout, fut).await {
        Ok(Ok(())) => Ok(elapsed_ms(start)),
        Ok(Err(err)) => Err(FcmProbeFailure::Failed {
            latency_ms: elapsed_ms(start),
            detail: err.to_string(),
        }),
        Err(_) => Err(FcmProbeFailure::Timeout {
            latency_ms: elapsed_ms(start),
        }),
    }
}

async fn read_http_connect_headers(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(256);
    let mut chunk = [0u8; 256];
    loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let status_line = std::str::from_utf8(&buf[..pos])
                .ok()
                .and_then(|s| s.lines().next())
                .unwrap_or("non-utf8 response");
            if !(status_line.starts_with("HTTP/1.1 200") || status_line.starts_with("HTTP/1.0 200"))
            {
                return Err(io::Error::other(format!("CONNECT rejected: {status_line}")));
            }
            return Ok(buf[pos + 4..].to_vec());
        }
        if buf.len() >= MAX_CONNECT_HEADER_BYTES {
            return Err(io::Error::other("CONNECT response header too large"));
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            let raw = String::from_utf8_lossy(&buf);
            let first = raw.lines().next().unwrap_or("empty response");
            return Err(io::Error::other(format!("CONNECT rejected: {first}")));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

async fn perform_tls_client_hello_probe(
    stream: &mut TcpStream,
    server_name: &str,
    initial_leftover: &[u8],
) -> io::Result<()> {
    let hello = build_tls_client_hello(server_name);
    stream.write_all(&hello).await?;
    stream.flush().await?;

    let mut leftover = initial_leftover;
    let mut header = [0u8; 5];
    read_exact_with_leftover(stream, &mut leftover, &mut header)
        .await
        .map_err(|e| io::Error::new(e.kind(), format!("TLS handshake failed: {e}")))?;

    let kind = validate_tls_record_header(header).map_err(io::Error::other)?;
    match kind {
        TlsResponseKind::Handshake => {
            let mut hs_type = [0u8; 1];
            read_exact_with_leftover(stream, &mut leftover, &mut hs_type)
                .await
                .map_err(|e| io::Error::new(e.kind(), format!("TLS handshake truncated: {e}")))?;
            validate_tls_handshake_type(hs_type[0]).map_err(io::Error::other)?;
        }
        TlsResponseKind::Alert => {
            let mut alert = [0u8; 2];
            read_exact_with_leftover(stream, &mut leftover, &mut alert)
                .await
                .map_err(|e| io::Error::new(e.kind(), format!("TLS alert truncated: {e}")))?;
            validate_tls_alert(alert).map_err(io::Error::other)?;
        }
    }
    Ok(())
}

async fn read_exact_with_leftover(
    stream: &mut TcpStream,
    leftover: &mut &[u8],
    dst: &mut [u8],
) -> io::Result<()> {
    let take = leftover.len().min(dst.len());
    if take > 0 {
        dst[..take].copy_from_slice(&leftover[..take]);
        *leftover = &leftover[take..];
    }
    if take < dst.len() {
        stream.read_exact(&mut dst[take..]).await?;
    }
    Ok(())
}

/// Validates a 5-byte TLS record header from the remote peer.
pub(crate) fn validate_tls_record_header(header: [u8; 5]) -> Result<TlsResponseKind, String> {
    let content_type = header[0];
    let major = header[1];
    let minor = header[2];
    let record_len = u16::from_be_bytes([header[3], header[4]]);

    if major != 0x03 || minor > 0x04 {
        return Err(format!(
            "unexpected non-TLS response header: {content_type:02x} {major:02x} {minor:02x}"
        ));
    }
    if record_len == 0 || record_len > MAX_TLS_RECORD_LEN {
        return Err(format!("invalid TLS record length: {record_len}"));
    }

    match content_type {
        TLS_CONTENT_HANDSHAKE => Ok(TlsResponseKind::Handshake),
        TLS_CONTENT_ALERT => {
            if record_len < 2 {
                return Err(format!("TLS alert record too short: {record_len}"));
            }
            Ok(TlsResponseKind::Alert)
        }
        other => Err(format!("unexpected TLS record type: 0x{other:02x}")),
    }
}

/// Validates that the first handshake record sent by the server is `ServerHello` (`0x02`).
pub(crate) fn validate_tls_handshake_type(handshake_type: u8) -> Result<(), String> {
    if handshake_type == TLS_HANDSHAKE_SERVER_HELLO {
        Ok(())
    } else {
        Err(format!(
            "expected TLS ServerHello (0x02), got handshake type 0x{handshake_type:02x}"
        ))
    }
}

/// Validates a 2-byte TLS Alert record payload (`level` must be `1` warning or `2` fatal).
pub(crate) fn validate_tls_alert(alert: [u8; 2]) -> Result<(), String> {
    if matches!(alert[0], 1 | 2) {
        Ok(())
    } else {
        Err(format!("invalid TLS alert level: 0x{:02x}", alert[0]))
    }
}

/// Builds a minimal RFC 5246 TLS 1.2 ClientHello record with SNI for `server_name`.
pub(crate) fn build_tls_client_hello(server_name: &str) -> Vec<u8> {
    let mut random = [0u8; 32];
    let rng = SystemRandom::new();
    if rng.fill(&mut random).is_err() {
        for (idx, byte) in random.iter_mut().enumerate() {
            *byte = u8::try_from((idx.wrapping_mul(37).wrapping_add(11)) & 0xFF).unwrap_or(0x5A);
        }
    }

    let mut extensions = Vec::with_capacity(96);
    let name_bytes = server_name.as_bytes();
    if !name_bytes.is_empty() && name_bytes.len() <= 255 {
        let name_len = u16::try_from(name_bytes.len()).unwrap_or(0);
        let list_len = name_len.saturating_add(3);
        let ext_len = list_len.saturating_add(2);
        extensions.extend_from_slice(&[0x00, 0x00]); // server_name
        extensions.extend_from_slice(&ext_len.to_be_bytes());
        extensions.extend_from_slice(&list_len.to_be_bytes());
        extensions.push(0x00); // host_name
        extensions.extend_from_slice(&name_len.to_be_bytes());
        extensions.extend_from_slice(name_bytes);
    }

    // supported_groups (x25519, secp256r1, secp384r1)
    extensions.extend_from_slice(&[
        0x00, 0x0A, 0x00, 0x08, 0x00, 0x06, 0x00, 0x1D, 0x00, 0x17, 0x00, 0x18,
    ]);
    // ec_point_formats (uncompressed)
    extensions.extend_from_slice(&[0x00, 0x0B, 0x00, 0x02, 0x01, 0x00]);
    // signature_algorithms
    extensions.extend_from_slice(&[
        0x00, 0x0D, 0x00, 0x0E, 0x00, 0x0C, 0x04, 0x03, 0x08, 0x04, 0x04, 0x01, 0x05, 0x03, 0x08,
        0x05, 0x05, 0x01,
    ]);

    let cipher_suites: [u8; 12] = [
        0xC0, 0x2B, // ECDHE_ECDSA_AES_128_GCM_SHA256
        0xC0, 0x2F, // ECDHE_RSA_AES_128_GCM_SHA256
        0xC0, 0x2C, // ECDHE_ECDSA_AES_256_GCM_SHA384
        0xC0, 0x30, // ECDHE_RSA_AES_256_GCM_SHA384
        0xCC, 0xA9, // ECDHE_ECDSA_CHACHA20_POLY1305
        0xCC, 0xA8, // ECDHE_RSA_CHACHA20_POLY1305
    ];

    let mut body = Vec::with_capacity(64 + extensions.len());
    body.extend_from_slice(&[0x03, 0x03]); // TLS 1.2
    body.extend_from_slice(&random);
    body.push(0x00); // session_id_len = 0
    body.extend_from_slice(
        &u16::try_from(cipher_suites.len())
            .unwrap_or(0)
            .to_be_bytes(),
    );
    body.extend_from_slice(&cipher_suites);
    body.extend_from_slice(&[0x01, 0x00]); // compression: null
    body.extend_from_slice(&u16::try_from(extensions.len()).unwrap_or(0).to_be_bytes());
    body.extend_from_slice(&extensions);

    let hs_len_bytes = u32::try_from(body.len()).unwrap_or(0).to_be_bytes();
    let rec_len = u16::try_from(body.len().saturating_add(4)).unwrap_or(0);

    let mut record = Vec::with_capacity(9 + body.len());
    record.push(TLS_CONTENT_HANDSHAKE);
    record.extend_from_slice(&[0x03, 0x01]); // legacy record version TLS 1.0
    record.extend_from_slice(&rec_len.to_be_bytes());
    record.push(0x01); // ClientHello
    record.extend_from_slice(&hs_len_bytes[1..4]);
    record.extend_from_slice(&body);
    record
}
