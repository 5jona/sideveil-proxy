use std::time::Duration;

use proxy_core::rpc::{SiteProbeCategory, SiteProbeStatus};
use reqwest::Url;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::egress::{parse_cf_trace, parse_ipip_json, parse_ipsb_geoip, parse_ipwhois};
use super::fcm::{
    FCM_HOST, FCM_TARGET, FcmProbeFailure, TlsResponseKind, build_tls_client_hello,
    probe_fcm_over_proxy, validate_tls_alert, validate_tls_handshake_type,
    validate_tls_record_header,
};
use super::{
    CN_FALLBACK, CN_PRIMARY, PROXY_TARGETS, ProxySiteTarget, build_http_client,
    classify_2xx_or_3xx, classify_204_or_200, classify_claude_status, classify_netflix_status,
    classify_openai_status, execute_http_probe,
};

#[test]
fn status_classifiers_handle_ok_restricted_and_failed_codes() {
    assert_eq!(classify_204_or_200(204).0, SiteProbeStatus::Ok);
    assert_eq!(classify_204_or_200(200).0, SiteProbeStatus::Ok);
    assert_eq!(classify_204_or_200(302).0, SiteProbeStatus::Restricted);
    assert_eq!(classify_204_or_200(502).0, SiteProbeStatus::Failed);

    assert_eq!(classify_2xx_or_3xx(301).0, SiteProbeStatus::Ok);
    assert_eq!(classify_2xx_or_3xx(403).0, SiteProbeStatus::Restricted);
    assert_eq!(classify_2xx_or_3xx(500).0, SiteProbeStatus::Failed);

    assert_eq!(classify_openai_status(401).0, SiteProbeStatus::Ok);
    assert_eq!(classify_openai_status(403).0, SiteProbeStatus::Restricted);
    assert_eq!(classify_openai_status(451).0, SiteProbeStatus::Restricted);
    assert_eq!(classify_openai_status(503).0, SiteProbeStatus::Failed);

    assert_eq!(classify_claude_status(405).0, SiteProbeStatus::Ok);
    assert_eq!(classify_claude_status(400).0, SiteProbeStatus::Ok);
    assert_eq!(classify_claude_status(403).0, SiteProbeStatus::Restricted);

    assert_eq!(classify_netflix_status(200).0, SiteProbeStatus::Ok);
    assert_eq!(
        classify_netflix_status(404),
        (SiteProbeStatus::Restricted, Some("Originals only"))
    );
    assert_eq!(
        classify_netflix_status(403),
        (SiteProbeStatus::Restricted, Some("Region restricted"))
    );
}

#[test]
fn egress_parsers_extract_ip_geo_isp_and_asn() {
    let ipsb = parse_ipsb_geoip(
        r#"{"ip":"198.51.100.10","country_code":"JP","region":"Tokyo","city":"Tokyo","isp":"Example Transit","asn":64512}"#,
    )
    .expect("ipsb");
    assert_eq!(ipsb.ip.as_deref(), Some("198.51.100.10"));
    assert_eq!(ipsb.country.as_deref(), Some("JP"));
    assert_eq!(ipsb.city.as_deref(), Some("Tokyo"));
    assert_eq!(ipsb.isp.as_deref(), Some("Example Transit"));
    assert_eq!(ipsb.asn.as_deref(), Some("AS64512"));

    let ipwhois = parse_ipwhois(
        r#"{"success":true,"ip":"198.51.100.11","country_code":"SG","region":"Central","city":"Singapore","connection":{"asn":64513,"isp":"Example SG"}}"#,
    )
    .expect("ipwhois");
    assert_eq!(ipwhois.ip.as_deref(), Some("198.51.100.11"));
    assert_eq!(ipwhois.country.as_deref(), Some("SG"));
    assert_eq!(ipwhois.asn.as_deref(), Some("AS64513"));
    assert_eq!(ipwhois.isp.as_deref(), Some("Example SG"));
    assert!(parse_ipwhois(r#"{"success":false,"message":"rate limit"}"#).is_none());

    let ipip = parse_ipip_json(
        r#"{"ret":"ok","data":{"ip":"203.0.113.5","location":["中国","上海","上海","","电信"]}}"#,
    )
    .expect("ipip");
    assert_eq!(ipip.ip.as_deref(), Some("203.0.113.5"));
    assert_eq!(ipip.country.as_deref(), Some("中国"));
    assert_eq!(ipip.region.as_deref(), Some("上海"));
    assert_eq!(ipip.city.as_deref(), Some("上海"));
    assert_eq!(ipip.isp.as_deref(), Some("电信"));

    let cf = parse_cf_trace("fl=123f45\nip=198.51.100.12\nloc=US\n").expect("cf trace");
    assert_eq!(cf.ip.as_deref(), Some("198.51.100.12"));
    assert_eq!(cf.country.as_deref(), Some("US"));
}

#[test]
fn tls_client_hello_and_record_validation_enforce_protocol_structure() {
    let hello = build_tls_client_hello(FCM_HOST);
    assert_eq!(hello[0], 0x16);
    assert_eq!(&hello[1..3], &[0x03, 0x01]);
    let rec_len = usize::from(u16::from_be_bytes([hello[3], hello[4]]));
    assert_eq!(rec_len + 5, hello.len());
    assert_eq!(hello[5], 0x01); // ClientHello
    let hs_len =
        (usize::from(hello[6]) << 16) | (usize::from(hello[7]) << 8) | usize::from(hello[8]);
    assert_eq!(hs_len + 4, rec_len);
    assert_eq!(&hello[9..11], &[0x03, 0x03]); // TLS 1.2
    assert!(
        hello
            .windows(FCM_HOST.len())
            .any(|w| w == FCM_HOST.as_bytes()),
        "ClientHello should embed SNI {FCM_HOST}"
    );

    assert_eq!(
        validate_tls_record_header([0x16, 0x03, 0x03, 0x00, 0x40]),
        Ok(TlsResponseKind::Handshake)
    );
    assert_eq!(
        validate_tls_record_header([0x15, 0x03, 0x03, 0x00, 0x02]),
        Ok(TlsResponseKind::Alert)
    );
    assert!(validate_tls_record_header(*b"HTTP/").is_err());
    assert!(validate_tls_record_header([0x16, 0x03, 0x03, 0x00, 0x00]).is_err());
    assert!(validate_tls_record_header([0x15, 0x03, 0x03, 0x00, 0x01]).is_err());
    assert!(validate_tls_record_header([0x17, 0x03, 0x03, 0x00, 0x10]).is_err());

    assert!(validate_tls_handshake_type(0x02).is_ok());
    assert!(validate_tls_handshake_type(0x01).is_err());
    assert!(validate_tls_alert([0x02, 0x28]).is_ok());
    assert!(validate_tls_alert([0x00, 0x28]).is_err());
}

#[tokio::test]
async fn fcm_proxy_probe_requires_real_tls_response_after_http_connect_200() {
    // 1) Optimistic CONNECT 200 followed by real ServerHello after upstream RTT succeeds.
    let ok_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind ok");
    let ok_port = ok_listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        if let Ok((mut sock, _)) = ok_listener.accept().await {
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await;
            let n = sock.read(&mut buf).await.unwrap_or(0);
            assert!(n >= 9 && buf[0] == 0x16 && buf[5] == 0x01);
            tokio::time::sleep(Duration::from_millis(25)).await;
            let _ = sock
                .write_all(&[0x16, 0x03, 0x03, 0x00, 0x05, 0x02, 0x00, 0x00, 0x01, 0x00])
                .await;
        }
    });
    let rtt = probe_fcm_over_proxy(ok_port, Duration::from_secs(2))
        .await
        .expect("real ServerHello should succeed");
    assert!(
        rtt >= 20,
        "expected measured upstream RTT >= 20ms, got {rtt}ms"
    );

    // 2) Optimistic CONNECT 200 followed by immediate EOF (dead upstream) must fail.
    let eof_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind eof");
    let eof_port = eof_listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        if let Ok((mut sock, _)) = eof_listener.accept().await {
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await;
            let _ = sock.read(&mut buf).await;
        }
    });
    let err = probe_fcm_over_proxy(eof_port, Duration::from_secs(2))
        .await
        .expect_err("EOF after CONNECT 200 must fail");
    assert!(matches!(err, FcmProbeFailure::Failed { .. }));

    // 3) Optimistic CONNECT 200 followed by non-TLS plaintext must fail.
    let bad_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind bad");
    let bad_port = bad_listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        if let Ok((mut sock, _)) = bad_listener.accept().await {
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await;
            let _ = sock.read(&mut buf).await;
            let _ = sock.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
        }
    });
    let bad_err = probe_fcm_over_proxy(bad_port, Duration::from_secs(2))
        .await
        .expect_err("non-TLS response must fail");
    assert!(matches!(bad_err, FcmProbeFailure::Failed { .. }));
}

#[tokio::test]
async fn all_probe_targets_build_cleanly_and_netflix_redirects_never_fail_with_builder_error() {
    let direct_client = build_http_client(None).expect("direct probe client");
    let proxy_client = build_http_client(Some(7890)).expect("proxy probe client");
    assert_eq!(PROXY_TARGETS.len(), 6);
    assert!(!FCM_TARGET.is_empty() && !build_tls_client_hello(FCM_HOST).is_empty());

    for target in [&CN_PRIMARY, &CN_FALLBACK]
        .into_iter()
        .chain(PROXY_TARGETS.iter())
    {
        for client in [&direct_client, &proxy_client] {
            let parsed = Url::parse(target.url).expect("target URL must parse");
            let built = client.get(parsed).build();
            assert!(
                built.is_ok(),
                "target {} failed request build: {:?}",
                target.id,
                built.err()
            );
        }
    }

    // 1) Relative locale + special-char redirect (`/title/...` -> `/sg/title/...?q={a}|b^c#top` -> 200 OK).
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        for _ in 0..2 {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let resp = if req.starts_with("GET /title/81280792 ") {
                    "HTTP/1.1 302 Found\r\nLocation: /sg/title/81280792?ctx={a}|b^c#top\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                };
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        }
    });
    let url_ok: &'static str = Box::leak(format!("http://{addr}/title/81280792").into_boxed_str());
    let target_ok = ProxySiteTarget {
        id: "netflix",
        name: "Netflix",
        category: SiteProbeCategory::Streaming,
        url: url_ok,
        follow_redirects: true,
        classify: classify_netflix_status,
    };
    let res_ok = execute_http_probe(&direct_client, &target_ok).await;
    assert_eq!(res_ok.status, SiteProbeStatus::Ok);
    assert_eq!(res_ok.http_status, Some(200));

    // 2) Non-HTTP app deep-link redirect (`nflx://...`) must NOT produce reqwest "builder error".
    let scheme_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind scheme");
    let scheme_addr = scheme_listener.local_addr().expect("addr");
    tokio::spawn(async move {
        if let Ok((mut sock, _)) = scheme_listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(
                    b"HTTP/1.1 302 Found\r\nLocation: nflx://www.netflix.com/title/81280792\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
        }
    });
    let url_scheme: &'static str =
        Box::leak(format!("http://{scheme_addr}/title/81280792").into_boxed_str());
    let target_scheme = ProxySiteTarget {
        url: url_scheme,
        ..target_ok
    };
    let res_scheme = execute_http_probe(&direct_client, &target_scheme).await;
    assert_eq!(res_scheme.status, SiteProbeStatus::Restricted);
    assert_eq!(res_scheme.http_status, Some(302));
    assert_ne!(res_scheme.detail.as_deref(), Some("builder error"));
}
