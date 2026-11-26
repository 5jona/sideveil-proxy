use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

async fn spawn_mock_http(response: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind local test server");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut req_buf = [0u8; 1024];
            let _ = sock.read(&mut req_buf).await;
            let _ = sock.write_all(response.as_bytes()).await;
            let _ = sock.shutdown().await;
        }
    });
    format!("http://{addr}/sub")
}

#[tokio::test]
async fn streaming_cap_rejects_oversized_chunked_response() {
    let body = "a".repeat(2048);
    let resp = format!(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
        body.len()
    );
    let url = spawn_mock_http(resp).await;
    let err = fetch_subscription_with_limit(&url, 1024)
        .await
        .expect_err("must reject oversized streamed payload");
    assert!(matches!(err, FetchError::TooLarge));
}

#[tokio::test]
async fn redirect_to_disallowed_scheme_is_rejected() {
    let resp = "HTTP/1.1 302 Found\r\nLocation: file:///etc/passwd\r\nContent-Length: 0\r\n\r\n"
        .to_owned();
    let url = spawn_mock_http(resp).await;
    let err = fetch_subscription_with_limit(&url, 1024)
        .await
        .expect_err("must reject redirect to non-http scheme");
    assert!(matches!(
        err,
        FetchError::Http(_) | FetchError::Status(302) | FetchError::InvalidUrl(_)
    ));
}

#[tokio::test]
async fn direct_bypass_relay_fetches_http_payload() {
    let body = "proxies:\n  - { name: Demo, type: ss, server: 1.2.3.4, port: 443 }\n";
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let url = spawn_mock_http(resp).await;
    let fetched = fetch_via_direct_bypass(&url, 8192)
        .await
        .expect("direct bypass relay fetch");
    assert_eq!(fetched.raw_yaml, body);
}

#[tokio::test]
async fn bypass_relay_rejects_unauthenticated_clients_with_407() {
    let relay = BypassRelay::start().await.expect("start relay");
    let mut sock = tokio::net::TcpStream::connect(relay.addr())
        .await
        .expect("connect relay");
    sock.write_all(b"CONNECT example.invalid:443 HTTP/1.1\r\nHost: example.invalid:443\r\n\r\n")
        .await
        .expect("write unauth request");
    let mut buf = [0u8; 256];
    let n = sock.read(&mut buf).await.expect("read response");
    let resp = String::from_utf8_lossy(&buf[..n]);
    assert!(
        resp.starts_with("HTTP/1.1 407"),
        "expected 407 Proxy Authentication Required, got: {resp}"
    );
}

#[tokio::test]
async fn fetch_errors_never_leak_url_path_or_query_token() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let closed_addr = listener.local_addr().expect("closed addr");
    drop(listener);

    let secret_url =
        format!("http://{closed_addr}/api/v1/private-path?token=demo-secret-key-42&flag=1");
    let err = fetch_subscription_with_limit(&secret_url, 8192)
        .await
        .expect_err("connection to closed port must fail");
    let rendered = err.to_string();
    assert!(rendered.contains(&format!("http://{closed_addr}")));
    assert!(
        !rendered.contains("private-path"),
        "leaked path: {rendered}"
    );
    assert!(
        !rendered.contains("demo-secret-key-42"),
        "leaked token: {rendered}"
    );
    assert!(!rendered.contains("token="), "leaked query: {rendered}");

    let redirect_resp =
        "HTTP/1.1 302 Found\r\nLocation: file:///etc/shadow?secret=leak-99\r\nContent-Length: 0\r\n\r\n"
            .to_owned();
    let base_url = spawn_mock_http(redirect_resp).await;
    let secret_redirect_url = format!("{base_url}/hidden-sub?token=redirect-secret-77");
    let redir_err = fetch_subscription_with_limit(&secret_redirect_url, 8192)
        .await
        .expect_err("disallowed redirect must fail");
    let redir_rendered = redir_err.to_string();
    assert!(
        !redir_rendered.contains("hidden-sub"),
        "leaked path: {redir_rendered}"
    );
    assert!(
        !redir_rendered.contains("redirect-secret-77"),
        "leaked token: {redir_rendered}"
    );
    assert!(
        !redir_rendered.contains("leak-99"),
        "leaked target: {redir_rendered}"
    );
}
