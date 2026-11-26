//! Single source of truth for JSON-RPC 2.0 method constants, error codes, DTOs, and event names
//! shared between `sideveil-proxy-daemon` and the SideVeil Proxy WebUI.
//!
//! All wire definitions are generated deterministically from `contracts/proxy.contract.json`.

pub use crate::generated::constants::{error_codes, events, methods};
pub use crate::generated::models::{
    CheckCoreUpdateParams, CloseConnectionsResponse, ConnectivityTestResponse, CoreUpdateChannel,
    CoreUpdateInfo, CoreUpdatePhase, CoreUpdateStatusResponse, DiagnosticCheckItem,
    DiagnosticStatus, DiagnosticsResponse, EgressIpInfo, EgressIpResponse, ListConnectionsParams,
    ListConnectionsResponse, NodesListResponse, ProxyConnectionItem, ProxyTrafficResponse,
    SelectNodeParams, SelectNodeResponse, SetAutoUpdateParams, SetEnabledParams, SetModeParams,
    SiteProbeCategory, SiteProbeItem, SiteProbeStatus, StartCoreUpdateParams, SubscriptionIdParams,
    SubscriptionImportParams, SubscriptionImportResponse, SubscriptionListResponse,
    SubscriptionRefreshResponse, TestDelayParams, TestDelayResponse, TestGroupDelayParams,
    TestGroupDelayResponse, UpdateSubscriptionParams,
};
pub use crate::generated::settings::{
    AppRoutingConfig, AppRoutingMode, ProxySettingsResponse, QuicMode, SetAppRoutingParams,
    ToggleAppPackageParams, UpdateAdvancedConfigParams,
};
