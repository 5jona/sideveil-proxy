use std::net::{IpAddr, Ipv4Addr};

use proxy_core::rpc::DiagnosticStatus;
use proxy_core::types::{DnsEnhancedMode, RoutingMode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::probes::{evaluate_dns_hijack_ip, probe_google_204};

#[test]
fn dns_hijack_flags_real_ip_under_tun_fake_ip_and_allows_redir_host() {
    let real_ip = IpAddr::V4(Ipv4Addr::new(142, 250, 1, 1));
    let fake_v4 = IpAddr::V4(Ipv4Addr::new(198, 19, 0, 5));
    let fake_v6: IpAddr = "fc00::42".parse().expect("v6");

    let leak = evaluate_dns_hijack_ip(real_ip, true, RoutingMode::Tun, DnsEnhancedMode::FakeIp, 5);
    assert_eq!(leak.status, DiagnosticStatus::Fail);
    assert!(leak.summary.contains("non-Fake-IP"));

    let ok_v4 = evaluate_dns_hijack_ip(fake_v4, true, RoutingMode::Tun, DnsEnhancedMode::FakeIp, 3);
    assert_eq!(ok_v4.status, DiagnosticStatus::Ok);
    let ok_v6 = evaluate_dns_hijack_ip(fake_v6, true, RoutingMode::Tun, DnsEnhancedMode::FakeIp, 3);
    assert_eq!(ok_v6.status, DiagnosticStatus::Ok);

    let ok_redir = evaluate_dns_hijack_ip(
        real_ip,
        true,
        RoutingMode::Tun,
        DnsEnhancedMode::RedirHost,
        4,
    );
    assert_eq!(ok_redir.status, DiagnosticStatus::Ok);

    let ok_local = evaluate_dns_hijack_ip(
        real_ip,
        true,
        RoutingMode::Local,
        DnsEnhancedMode::FakeIp,
        4,
    );
    assert_eq!(ok_local.status, DiagnosticStatus::Ok);
}

#[tokio::test]
async fn google_204_distinguishes_502_upstream_failure_from_closed_local_port() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock proxy");
    let port = listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(
                    b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
        }
    });
    let res_502 = probe_google_204(port, true).await;
    assert_eq!(res_502.status, DiagnosticStatus::Fail);
    assert!(res_502.summary.contains("502"));
    assert!(res_502.summary.contains("Upstream"));

    let closed = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let closed_port = closed.local_addr().expect("addr").port();
    drop(closed);
    let res_closed = probe_google_204(closed_port, true).await;
    assert_eq!(res_closed.status, DiagnosticStatus::Fail);
    assert!(res_closed.summary.contains("Local proxy port"));
}
