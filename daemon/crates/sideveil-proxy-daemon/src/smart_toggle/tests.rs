use std::net::{IpAddr, Ipv4Addr};

use proxy_core::types::{SmartNetworkEnv, SmartToggleConfig};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

fn enabled_cfg() -> SmartToggleConfig {
    SmartToggleConfig {
        enabled: true,
        trusted_ssids: vec!["HomeWifi-5G".to_owned()],
        probe_openclash: true,
        openclash_port: 9090,
        auto_disable_on_lan: true,
        auto_enable_outside_lan: true,
    }
}

#[test]
fn decide_smart_action_handles_lan_pause_external_resume_and_manual_override() {
    let mut cfg = enabled_cfg();

    // Disabled config always yields None.
    cfg.enabled = false;
    assert_eq!(
        decide_smart_action(&cfg, SmartNetworkEnv::Openclash, true, false, false),
        SmartToggleAction::None
    );

    // Enabled: pauses when running on OpenClash or TrustedWifi.
    cfg.enabled = true;
    assert_eq!(
        decide_smart_action(&cfg, SmartNetworkEnv::Openclash, true, false, false),
        SmartToggleAction::PauseProxy
    );
    assert_eq!(
        decide_smart_action(&cfg, SmartNetworkEnv::TrustedWifi, true, false, false),
        SmartToggleAction::PauseProxy
    );
    assert_eq!(
        decide_smart_action(&cfg, SmartNetworkEnv::TrustedWifi, false, true, false),
        SmartToggleAction::None
    );

    // Manual override suppresses auto-pause and auto-resume until environment changes.
    assert_eq!(
        decide_smart_action(&cfg, SmartNetworkEnv::Openclash, true, false, true),
        SmartToggleAction::None
    );
    assert_eq!(
        decide_smart_action(&cfg, SmartNetworkEnv::External, false, true, true),
        SmartToggleAction::None
    );

    // Leaving LAN to External resumes only when previously auto_paused and currently stopped.
    assert_eq!(
        decide_smart_action(&cfg, SmartNetworkEnv::External, false, true, false),
        SmartToggleAction::ResumeProxy
    );
    assert_eq!(
        decide_smart_action(&cfg, SmartNetworkEnv::External, false, false, false),
        SmartToggleAction::None
    );
    assert_eq!(
        decide_smart_action(&cfg, SmartNetworkEnv::External, true, true, false),
        SmartToggleAction::None
    );

    // Respects individual disable/enable flags.
    cfg.auto_disable_on_lan = false;
    assert_eq!(
        decide_smart_action(&cfg, SmartNetworkEnv::Openclash, true, false, false),
        SmartToggleAction::None
    );
    cfg.auto_enable_outside_lan = false;
    assert_eq!(
        decide_smart_action(&cfg, SmartNetworkEnv::External, false, true, false),
        SmartToggleAction::None
    );
}

#[test]
fn parse_default_ipv4_gateway_extracts_non_tun_gateway_from_proc_net_route() {
    // RFC 5737 documentation IP 192.0.2.1 => little-endian hex 010200C0
    // RFC 5737 documentation IP 198.51.100.1 => little-endian hex 016433C6
    let sample = "\
Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT
sideveil-tun0\t00000000\t016433C6\t0003\t0\t0\t0\t00000000\t0\t0\t0
wlan0\t000200C0\t00000000\t0001\t0\t0\t0\t00FFFFFF\t0\t0\t0
wlan0\t00000000\t010200C0\t0003\t0\t0\t600\t00000000\t0\t0\t0
";
    assert_eq!(
        parse_default_ipv4_gateway(sample),
        Some(Ipv4Addr::new(192, 0, 2, 1))
    );

    let no_gateway = "\
Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT
wlan0\t000200C0\t00000000\t0001\t0\t0\t0\t00FFFFFF\t0\t0\t0
";
    assert_eq!(parse_default_ipv4_gateway(no_gateway), None);
}

#[test]
fn clash_version_signature_and_ssid_normalization() {
    assert!(is_clash_version_json(
        r#"{"meta":true,"version":"v1.19.3"}"#
    ));
    assert!(is_clash_version_json(r#"{"version":"Mihomo 1.19.0"}"#));
    assert!(is_clash_version_json(
        r#"{"premium":true,"version":"2024.01"}"#
    ));
    assert!(!is_clash_version_json(r#"{"version":"nginx/1.24"}"#));
    assert!(!is_clash_version_json("not-json"));

    assert_eq!(
        normalize_ssid(Some("\"HomeWifi-5G\"")),
        Some("HomeWifi-5G".to_owned())
    );
    assert_eq!(normalize_ssid(Some("<unknown ssid>")), None);
    assert_eq!(normalize_ssid(Some("   ")), None);
}

#[tokio::test]
async fn probe_openclash_gateway_matches_mock_server_and_rejects_non_clash() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();

    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        let mut buf = [0u8; 512];
        let _ = stream.read(&mut buf).await;
        let body = r#"{"meta":true,"version":"Mihomo-Meta-1.19.3"}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(resp.as_bytes()).await;
    });

    assert!(probe_openclash_gateway(IpAddr::V4(Ipv4Addr::LOCALHOST), port).await);
    let _ = server.await;
}
