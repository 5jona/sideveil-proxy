//! Golden wire JSON fixture round-trip verification for `proxy-core` generated DTOs.

use std::fmt::Debug;
use std::fs;
use std::path::{Path, PathBuf};

use proxy_core::rpc::{
    DiagnosticsResponse, ListConnectionsResponse, NodesListResponse, ProxySettingsResponse,
    ProxyTrafficResponse, SelectNodeResponse, SubscriptionImportResponse, SubscriptionListResponse,
    SubscriptionRefreshResponse, TestDelayResponse, TestGroupDelayResponse,
};
use proxy_core::types::{
    ProxyAdvancedConfig, ProxyRunState, ProxyStatusResponse, SmartNetworkEnv,
    SmartToggleRuntimeState,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../contracts/fixtures")
}

fn read_fixture(name: &str) -> String {
    let path = fixtures_dir().join(name);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read fixture {}: {e}", path.display()))
}

fn assert_round_trip<T>(name: &str) -> T
where
    T: DeserializeOwned + Serialize + PartialEq + Debug,
{
    let raw = read_fixture(name);
    let parsed: T = serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("fixture {name} failed to deserialize: {e}"));
    let reencoded = serde_json::to_value(&parsed)
        .unwrap_or_else(|e| panic!("fixture {name} failed to re-serialize: {e}"));
    let expected: Value =
        serde_json::from_str(&raw).unwrap_or_else(|e| panic!("fixture {name} invalid JSON: {e}"));
    assert_eq!(
        reencoded, expected,
        "fixture {name} wire JSON drifted on round-trip"
    );
    let reparsed: T = serde_json::from_value(reencoded)
        .unwrap_or_else(|e| panic!("fixture {name} failed second deserialize: {e}"));
    assert_eq!(parsed, reparsed, "fixture {name} struct inequality");
    parsed
}

#[test]
fn golden_positive_fixtures_round_trip_losslessly() {
    let running: ProxyStatusResponse = assert_round_trip("ProxyStatusResponse.running.json");
    assert_eq!(running.run_state(), ProxyRunState::Running);

    let stopped: ProxyStatusResponse = assert_round_trip("ProxyStatusResponse.stopped.json");
    assert_eq!(stopped.run_state(), ProxyRunState::Stopped);

    let fallback: ProxyStatusResponse = assert_round_trip("ProxyStatusResponse.fallback.json");
    assert_eq!(fallback.run_state(), ProxyRunState::Fallback);

    let subs: SubscriptionListResponse =
        assert_round_trip("SubscriptionListResponse.populated.json");
    assert_eq!(subs.subscriptions.len(), 2);

    let imported: SubscriptionImportResponse =
        assert_round_trip("SubscriptionImportResponse.created.json");
    assert_eq!(imported.active_id.as_deref(), Some("sub-1700000002-2"));

    let _refreshed: SubscriptionRefreshResponse =
        assert_round_trip("SubscriptionRefreshResponse.ok.json");

    let live_nodes: NodesListResponse = assert_round_trip("NodesListResponse.live.json");
    assert!(live_nodes.live);

    let offline_nodes: NodesListResponse = assert_round_trip("NodesListResponse.offline.json");
    assert!(!offline_nodes.live);

    let _selected: SelectNodeResponse = assert_round_trip("SelectNodeResponse.ok.json");
    let _delay: TestDelayResponse = assert_round_trip("TestDelayResponse.ok.json");
    let group_delay: TestGroupDelayResponse =
        assert_round_trip("TestGroupDelayResponse.mixed.json");
    assert_eq!(group_delay.delays.get("Node-Alpha-01"), Some(&Some(42)));
    assert_eq!(group_delay.delays.get("Node-Beta-02"), Some(&None));

    let default_settings: ProxySettingsResponse =
        assert_round_trip("ProxySettingsResponse.default.json");
    assert_eq!(default_settings.advanced, ProxyAdvancedConfig::default());
    assert_eq!(
        default_settings.smart_state.environment,
        SmartNetworkEnv::Unknown
    );

    let openclash_settings: ProxySettingsResponse =
        assert_round_trip("ProxySettingsResponse.openclash.json");
    assert_eq!(
        openclash_settings.smart_state.environment,
        SmartNetworkEnv::Openclash
    );
    assert!(openclash_settings.smart_state.auto_paused);

    let traffic: ProxyTrafficResponse = assert_round_trip("ProxyTrafficResponse.ok.json");
    assert_eq!(traffic.active_connections, 14);

    let conns: ListConnectionsResponse = assert_round_trip("ListConnectionsResponse.ok.json");
    assert_eq!(conns.connections.len(), 1);

    let diag: DiagnosticsResponse = assert_round_trip("DiagnosticsResponse.ok.json");
    assert_eq!(diag.items.len(), 2);
    assert!(diag.core_log_tail.is_none());

    let diag_tail: DiagnosticsResponse = assert_round_trip("DiagnosticsResponse.withLogTail.json");
    assert_eq!(diag_tail.items.len(), 1);
    assert_eq!(diag_tail.core_log_tail.as_ref().map(Vec::len), Some(1));
}

#[test]
fn golden_invalid_fixtures_are_rejected_by_serde() {
    for (file, check_fn) in [
        (
            "invalid-status-bad-mode.json",
            (|v: Value| serde_json::from_value::<ProxyStatusResponse>(v).is_err())
                as fn(Value) -> bool,
        ),
        ("invalid-status-port-overflow.json", |v: Value| {
            serde_json::from_value::<ProxyStatusResponse>(v).is_err()
        }),
        ("invalid-nodes-missing-groups.json", |v: Value| {
            serde_json::from_value::<NodesListResponse>(v).is_err()
        }),
        ("invalid-settings-bad-stack.json", |v: Value| {
            serde_json::from_value::<ProxyAdvancedConfig>(v).is_err()
        }),
        ("invalid-settings-bad-env.json", |v: Value| {
            serde_json::from_value::<SmartToggleRuntimeState>(v).is_err()
        }),
    ] {
        let wrapper: Value = serde_json::from_str(&read_fixture(file)).expect("wrapper json");
        let data = wrapper
            .get("data")
            .cloned()
            .unwrap_or_else(|| panic!("missing data in {file}"));
        assert!(
            check_fn(data),
            "expected serde to reject invalid fixture {file}"
        );
    }
}
