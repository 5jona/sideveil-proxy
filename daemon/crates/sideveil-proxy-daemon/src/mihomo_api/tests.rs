use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::delay::{BATCH_NODE_TIMEOUT_MAX_MS, GROUP_DELAY_CONCURRENCY, select_testable_members};
use super::views::RawProxyEntry;
use super::{MihomoApiClient, delay_http_timeout};

async fn spawn_status_server(status_line: &'static str, body: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut req = [0u8; 1024];
            let _ = sock.read(&mut req).await;
            let resp = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });
    addr.to_string()
}

fn raw_entry(name: &str, proxy_type: &str, all: &[&str]) -> RawProxyEntry {
    RawProxyEntry {
        name: name.to_owned(),
        proxy_type: proxy_type.to_owned(),
        now: all.first().map(|s| (*s).to_owned()),
        all: all.iter().map(|s| (*s).to_owned()).collect(),
        alive: true,
        history: Vec::new(),
    }
}

#[test]
fn delay_http_timeout_stays_strictly_under_20s() {
    assert_eq!(delay_http_timeout(5_000, 3_000).as_millis(), 8_000);
    assert!(delay_http_timeout(15_000, 3_000).as_millis() < 20_000);
    assert!(delay_http_timeout(30_000, 8_000).as_millis() < 20_000);
}

#[tokio::test]
async fn test_group_delay_returns_empty_map_on_503_and_504() {
    for status in ["503 Service Unavailable", "504 Gateway Timeout"] {
        let addr = spawn_status_server(
            status,
            r#"{"message":"An error occurred in the delay test"}"#,
        )
        .await;
        let client = MihomoApiClient::new(&addr, "sv-test".to_owned()).expect("client");
        let delays = client
            .test_group_delay("PROXY", "http://www.gstatic.com/generate_204", 5_000)
            .await
            .expect("503/504 should gracefully yield empty delays");
        assert!(delays.is_empty());
    }
}

#[test]
fn select_testable_members_skips_builtins_and_deduplicates() {
    let mut proxies = HashMap::new();
    proxies.insert(
        "PROXY".to_owned(),
        raw_entry(
            "PROXY",
            "Selector",
            &[
                "Auto",
                "HK-01",
                "DIRECT",
                "REJECT",
                "REJECT-DROP",
                "PASS",
                "COMPATIBLE",
                "CustomDirect",
                "HK-01",
                "US-02",
            ],
        ),
    );
    proxies.insert("Auto".to_owned(), raw_entry("Auto", "URLTest", &["HK-01"]));
    proxies.insert("HK-01".to_owned(), raw_entry("HK-01", "Trojan", &[]));
    proxies.insert("US-02".to_owned(), raw_entry("US-02", "Vless", &[]));
    proxies.insert(
        "CustomDirect".to_owned(),
        raw_entry("CustomDirect", "Direct", &[]),
    );

    let members = select_testable_members(&proxies, "PROXY").expect("group exists");
    assert_eq!(members, vec!["Auto", "HK-01", "US-02"]);
    assert!(select_testable_members(&proxies, "MISSING").is_none());
}

async fn spawn_batched_delay_server(
    node_count: usize,
    fail_from: usize,
) -> (
    String,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
    tokio::task::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let max_timeout = Arc::new(AtomicUsize::new(0));

    let mut all_names: Vec<String> = (0..node_count).map(|i| format!("Node-{i:02}")).collect();
    all_names.extend(["DIRECT".to_owned(), "REJECT".to_owned()]);
    let mut proxies_obj = serde_json::Map::new();
    proxies_obj.insert(
        "PROXY".to_owned(),
        json!({
            "name": "PROXY", "type": "Selector", "now": "Node-00",
            "all": all_names, "alive": true, "history": []
        }),
    );
    for i in 0..node_count {
        let name = format!("Node-{i:02}");
        proxies_obj.insert(
            name.clone(),
            json!({ "name": name, "type": "Trojan", "alive": true, "history": [] }),
        );
    }
    let proxies_json = Arc::new(json!({ "proxies": proxies_obj }).to_string());
    let peak_srv = Arc::clone(&peak);
    let timeout_srv = Arc::clone(&max_timeout);

    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let proxies_body = Arc::clone(&proxies_json);
            let cur_ref = Arc::clone(&in_flight);
            let peak_ref = Arc::clone(&peak_srv);
            let tout_ref = Arc::clone(&timeout_srv);
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let Ok(n) = sock.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (status, body) = if path == "/proxies" {
                    ("200 OK", proxies_body.as_str().to_owned())
                } else if let Some(rest) = path.strip_prefix("/proxies/") {
                    let cur = cur_ref.fetch_add(1, Ordering::SeqCst) + 1;
                    peak_ref.fetch_max(cur, Ordering::SeqCst);
                    if let Some((_, q)) = rest.split_once('?') {
                        for pair in q.split('&') {
                            if let Some(ms) = pair
                                .strip_prefix("timeout=")
                                .and_then(|v| v.parse::<usize>().ok())
                            {
                                tout_ref.fetch_max(ms, Ordering::SeqCst);
                            }
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                    cur_ref.fetch_sub(1, Ordering::SeqCst);
                    let idx: usize = rest
                        .split('/')
                        .next()
                        .and_then(|n| n.strip_prefix("Node-"))
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(usize::MAX);
                    if idx >= fail_from {
                        ("504 Gateway Timeout", r#"{"message":"Timeout"}"#.to_owned())
                    } else {
                        ("200 OK", format!(r#"{{"delay":{}}}"#, 100 + idx))
                    }
                } else {
                    ("404 Not Found", r#"{"message":"not found"}"#.to_owned())
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });
    (addr, peak, max_timeout, handle)
}

#[tokio::test]
async fn test_group_delay_batched_bounds_concurrency_and_maps_timeouts() {
    let (addr, peak_in_flight, max_seen_timeout, server) = spawn_batched_delay_server(25, 22).await;

    let client = MihomoApiClient::new(&addr, "sv-test".to_owned()).expect("client");
    let delays = client
        .test_group_delay_batched("PROXY", "http://www.gstatic.com/generate_204", 10_000)
        .await
        .expect("batched delay ok");
    server.abort();

    assert_eq!(delays.len(), 25);
    assert!(!delays.contains_key("DIRECT"));
    assert!(!delays.contains_key("REJECT"));
    assert_eq!(delays.get("Node-00"), Some(&Some(100)));
    assert_eq!(delays.get("Node-21"), Some(&Some(121)));
    assert_eq!(delays.get("Node-22"), Some(&None));
    assert_eq!(delays.get("Node-24"), Some(&None));

    let peak = peak_in_flight.load(Ordering::SeqCst);
    assert!(
        peak <= GROUP_DELAY_CONCURRENCY,
        "peak concurrency {peak} exceeded limit {GROUP_DELAY_CONCURRENCY}"
    );
    assert!(peak >= 2, "expected concurrent probes, got peak={peak}");
    assert_eq!(
        max_seen_timeout.load(Ordering::SeqCst),
        usize::try_from(BATCH_NODE_TIMEOUT_MAX_MS).expect("usize")
    );
}

#[tokio::test]
async fn test_group_delay_batched_falls_back_to_group_endpoint_when_group_missing() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();

    let server = tokio::spawn(async move {
        for _ in 0..2 {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let mut buf = [0u8; 1024];
            let Ok(n) = sock.read(&mut buf).await else {
                continue;
            };
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let body = if path == "/proxies" {
                r#"{"proxies":{}}"#
            } else if path.starts_with("/group/FALLBACK/delay") {
                r#"{"Node-A":142}"#
            } else {
                "{}"
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });

    let client = MihomoApiClient::new(&addr, "sv-test".to_owned()).expect("client");
    let delays = client
        .test_group_delay_batched("FALLBACK", "http://www.gstatic.com/generate_204", 5_000)
        .await
        .expect("fallback delay ok");
    let _ = server.await;
    assert_eq!(delays.get("Node-A"), Some(&Some(142)));
}
