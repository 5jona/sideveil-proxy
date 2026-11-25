use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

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
