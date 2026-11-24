//! Active network probes (`dns_hijack`, `google_204`, `fcm_5228`) for [`super::run_diagnostics`].

use std::net::IpAddr;
use std::time::{Duration, Instant};

use proxy_core::rpc::{DiagnosticCheckItem, DiagnosticStatus};
use reqwest::{Client, Proxy};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const NET_PROBE_TIMEOUT: Duration = Duration::from_secs(4);
const GOOGLE_204_URL: &str = "http://connectivitycheck.gstatic.com/generate_204";
const FCM_TARGET: &str = "mtalk.google.com:5228";

pub(super) async fn probe_dns_hijack() -> DiagnosticCheckItem {
    let start = Instant::now();
    match tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::lookup_host("www.gstatic.com:80"),
    )
    .await
    {
        Ok(Ok(mut addrs)) => {
            let latency_ms = elapsed_ms(start);
            if let Some(addr) = addrs.next() {
                let ip = addr.ip();
                let fake = is_fake_ip(ip);
                DiagnosticCheckItem {
                    id: "dns_hijack".to_owned(),
                    status: DiagnosticStatus::Ok,
                    summary: if fake {
                        format!("DNS resolved via Fake-IP ({ip})")
                    } else {
                        format!("DNS resolved ({ip})")
                    },
                    detail: Some(format!("www.gstatic.com -> {ip}")),
                    latency_ms: Some(latency_ms),
                }
            } else {
                DiagnosticCheckItem {
                    id: "dns_hijack".to_owned(),
                    status: DiagnosticStatus::Fail,
                    summary: "DNS lookup returned no addresses".to_owned(),
                    detail: None,
                    latency_ms: Some(latency_ms),
                }
            }
        }
        Ok(Err(err)) => DiagnosticCheckItem {
            id: "dns_hijack".to_owned(),
            status: DiagnosticStatus::Fail,
            summary: "DNS resolution failed".to_owned(),
            detail: Some(err.to_string()),
            latency_ms: Some(elapsed_ms(start)),
        },
        Err(_) => DiagnosticCheckItem {
            id: "dns_hijack".to_owned(),
            status: DiagnosticStatus::Fail,
            summary: "DNS resolution timed out (3s)".to_owned(),
            detail: None,
            latency_ms: Some(elapsed_ms(start)),
        },
    }
}

pub(super) async fn probe_google_204(mixed_port: u16, running: bool) -> DiagnosticCheckItem {
    let start = Instant::now();
    let mut builder = Client::builder().timeout(NET_PROBE_TIMEOUT);
    if running && let Ok(proxy) = Proxy::all(format!("http://127.0.0.1:{mixed_port}")) {
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    let client = match builder.build() {
        Ok(c) => c,
        Err(err) => {
            return DiagnosticCheckItem {
                id: "google_204".to_owned(),
                status: DiagnosticStatus::Fail,
                summary: "Failed to construct HTTP probe client".to_owned(),
                detail: Some(err.to_string()),
                latency_ms: None,
            };
        }
    };

    match client.get(GOOGLE_204_URL).send().await {
        Ok(resp) => {
            let status_code = resp.status().as_u16();
            let latency_ms = elapsed_ms(start);
            let via = if running { "proxy" } else { "direct" };
            let status = if status_code == 204 {
                DiagnosticStatus::Ok
            } else if resp.status().is_success() || resp.status().is_redirection() {
                DiagnosticStatus::Warn
            } else {
                DiagnosticStatus::Fail
            };
            DiagnosticCheckItem {
                id: "google_204".to_owned(),
                status,
                summary: format!("HTTP {status_code} via {via}"),
                detail: Some(GOOGLE_204_URL.to_owned()),
                latency_ms: Some(latency_ms),
            }
        }
        Err(err) => DiagnosticCheckItem {
            id: "google_204".to_owned(),
            status: DiagnosticStatus::Fail,
            summary: "Google 204 probe failed".to_owned(),
            detail: Some(err.to_string()),
            latency_ms: Some(elapsed_ms(start)),
        },
    }
}

pub(super) async fn probe_fcm_5228(mixed_port: u16, running: bool) -> DiagnosticCheckItem {
    let start = Instant::now();
    let probe = async {
        if running {
            let mut stream = TcpStream::connect(format!("127.0.0.1:{mixed_port}")).await?;
            let req = format!("CONNECT {FCM_TARGET} HTTP/1.1\r\nHost: {FCM_TARGET}\r\n\r\n");
            stream.write_all(req.as_bytes()).await?;
            let mut buf = [0u8; 256];
            let n = stream.read(&mut buf).await?;
            let resp = String::from_utf8_lossy(&buf[..n]);
            if resp.starts_with("HTTP/1.1 200") || resp.starts_with("HTTP/1.0 200") {
                Ok(())
            } else {
                let first_line = resp.lines().next().unwrap_or("empty response");
                Err(std::io::Error::other(format!(
                    "CONNECT rejected: {first_line}"
                )))
            }
        } else {
            let _stream = TcpStream::connect(FCM_TARGET).await?;
            Ok(())
        }
    };

    match tokio::time::timeout(NET_PROBE_TIMEOUT, probe).await {
        Ok(Ok(())) => DiagnosticCheckItem {
            id: "fcm_5228".to_owned(),
            status: DiagnosticStatus::Ok,
            summary: format!(
                "FCM push channel ({FCM_TARGET}) reachable via {}",
                if running { "proxy" } else { "direct" }
            ),
            detail: None,
            latency_ms: Some(elapsed_ms(start)),
        },
        Ok(Err(err)) => DiagnosticCheckItem {
            id: "fcm_5228".to_owned(),
            status: DiagnosticStatus::Fail,
            summary: "FCM port 5228 unreachable".to_owned(),
            detail: Some(err.to_string()),
            latency_ms: Some(elapsed_ms(start)),
        },
        Err(_) => DiagnosticCheckItem {
            id: "fcm_5228".to_owned(),
            status: DiagnosticStatus::Fail,
            summary: "FCM port 5228 timed out (4s)".to_owned(),
            detail: None,
            latency_ms: Some(elapsed_ms(start)),
        },
    }
}

fn is_fake_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            octets[0] == 198 && octets[1] == 18
        }
        IpAddr::V6(v6) => {
            let segs = v6.segments();
            segs[0] == 0xfc00 && (segs[1] & 0xc000) == 0
        }
    }
}

fn elapsed_ms(start: Instant) -> u32 {
    u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX)
}
