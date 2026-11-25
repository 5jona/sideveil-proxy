use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};

use super::dns::{is_fake_ip, resolve_marked_with_servers};

fn build_mock_dns_reply(query: &[u8], answers: &[(u16, &[u8])], truncated: bool) -> Vec<u8> {
    let mut resp = Vec::new();
    resp.extend_from_slice(&query[..2]); // TXID
    let flags_hi = 0x81 | if truncated { 0x02 } else { 0x00 };
    resp.push(flags_hi);
    resp.push(0x80); // RA=1, RCODE=0
    resp.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT=1
    resp.extend_from_slice(&(answers.len() as u16).to_be_bytes()); // ANCOUNT
    resp.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT
    resp.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT
    resp.extend_from_slice(&query[12..]); // Question copy

    for (rtype, rdata) in answers {
        resp.extend_from_slice(&[0xc0, 0x0c]); // Compressed pointer to question QNAME
        resp.extend_from_slice(&rtype.to_be_bytes());
        resp.extend_from_slice(&1u16.to_be_bytes()); // IN
        resp.extend_from_slice(&60u32.to_be_bytes()); // TTL
        resp.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        resp.extend_from_slice(rdata);
    }
    resp
}

#[test]
fn is_fake_ip_identifies_v4_and_v6_pools_accurately() {
    assert!(is_fake_ip(IpAddr::V4(Ipv4Addr::new(198, 18, 0, 1))));
    assert!(is_fake_ip(IpAddr::V4(Ipv4Addr::new(198, 19, 255, 254))));
    assert!(!is_fake_ip(IpAddr::V4(Ipv4Addr::new(198, 20, 0, 1))));
    assert!(!is_fake_ip(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))));

    assert!(is_fake_ip(IpAddr::V6("fc00::1".parse().expect("v6"))));
    assert!(is_fake_ip(IpAddr::V6("fc00:3fff::1".parse().expect("v6"))));
    assert!(!is_fake_ip(IpAddr::V6("fc00:4000::1".parse().expect("v6"))));
    assert!(!is_fake_ip(IpAddr::V6("fd00::1".parse().expect("v6"))));
    assert!(!is_fake_ip(IpAddr::V6("2001:db8::1".parse().expect("v6"))));
}

#[tokio::test]
async fn resolve_marked_handles_ip_literals_and_rejects_fake_ip_literals() {
    let v4 = resolve_marked_with_servers("127.0.0.1:8080", &[])
        .await
        .expect("v4 literal");
    assert_eq!(
        v4,
        vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080)]
    );

    let v6 = resolve_marked_with_servers("[2001:db8::1]:443", &[])
        .await
        .expect("v6 literal");
    assert_eq!(
        v6,
        vec![SocketAddr::new(
            IpAddr::V6("2001:db8::1".parse().expect("v6")),
            443
        )]
    );

    let fake_err = resolve_marked_with_servers("198.18.0.42:443", &[]).await;
    assert!(fake_err.is_err());
}

#[tokio::test]
async fn resolve_marked_udp_filters_fake_ip_and_keeps_real_records() {
    let udp = UdpSocket::bind("127.0.0.1:0").await.expect("bind mock dns");
    let dns_addr = udp.local_addr().expect("dns addr");

    tokio::spawn(async move {
        let mut buf = [0u8; 512];
        for _ in 0..2 {
            let Ok((n, peer)) = udp.recv_from(&mut buf).await else {
                break;
            };
            let q = &buf[..n];
            let qtype = u16::from_be_bytes([q[n - 4], q[n - 3]]);
            let reply = if qtype == 1 {
                build_mock_dns_reply(q, &[(1, &[198, 18, 0, 9]), (1, &[93, 184, 216, 34])], false)
            } else {
                let fake_v6: Ipv6Addr = "fc00::42".parse().expect("fake v6");
                let real_v6: Ipv6Addr = "2001:db8::2".parse().expect("real v6");
                build_mock_dns_reply(
                    q,
                    &[(28, &fake_v6.octets()), (28, &real_v6.octets())],
                    false,
                )
            };
            let _ = udp.send_to(&reply, peer).await;
        }
    });

    let resolved = resolve_marked_with_servers("sub.example.invalid:443", &[dns_addr])
        .await
        .expect("marked udp resolve");
    assert_eq!(
        resolved,
        vec![
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)), 443),
            SocketAddr::new(IpAddr::V6("2001:db8::2".parse().expect("v6")), 443),
        ]
    );
}

#[tokio::test]
async fn resolve_marked_falls_back_to_tcp_when_udp_response_is_truncated() {
    let tcp = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind tcp dns");
    let addr = tcp.local_addr().expect("tcp addr");
    let udp = UdpSocket::bind(addr).await.expect("bind same port udp");

    tokio::spawn(async move {
        let mut buf = [0u8; 512];
        for _ in 0..2 {
            if let Ok((n, peer)) = udp.recv_from(&mut buf).await {
                let tc_reply = build_mock_dns_reply(&buf[..n], &[], true);
                let _ = udp.send_to(&tc_reply, peer).await;
            }
        }
    });

    tokio::spawn(async move {
        for _ in 0..2 {
            let Ok((mut stream, _)) = tcp.accept().await else {
                break;
            };
            let mut len_buf = [0u8; 2];
            if stream.read_exact(&mut len_buf).await.is_err() {
                continue;
            }
            let len = usize::from(u16::from_be_bytes(len_buf));
            let mut q = vec![0u8; len];
            if stream.read_exact(&mut q).await.is_err() {
                continue;
            }
            let qtype = u16::from_be_bytes([q[len - 4], q[len - 3]]);
            let reply = if qtype == 1 {
                build_mock_dns_reply(&q, &[(1, &[203, 0, 113, 10])], false)
            } else {
                build_mock_dns_reply(&q, &[], false)
            };
            let rlen = (reply.len() as u16).to_be_bytes();
            let _ = stream.write_all(&rlen).await;
            let _ = stream.write_all(&reply).await;
        }
    });

    let resolved = resolve_marked_with_servers("tcp.example.invalid:8443", &[addr])
        .await
        .expect("tcp fallback resolve");
    assert_eq!(
        resolved,
        vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10)),
            8443
        )]
    );
}
