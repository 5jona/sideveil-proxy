//! Single source of truth for JSON-RPC 2.0 method constants, error codes, DTOs, and event names
//! shared between `sideveil-proxy-daemon` and the SideVeil Proxy WebUI.
//!
//! All wire definitions are generated deterministically from `contracts/proxy.contract.json`.

pub use crate::generated::constants::{error_codes, events, methods};
pub use crate::generated::models::{
    CloseConnectionsResponse, DiagnosticCheckItem, DiagnosticStatus, DiagnosticsResponse,
    ListConnectionsParams, ListConnectionsResponse, NodesListResponse, ProxyConnectionItem,
    ProxyTrafficResponse, SelectNodeParams, SelectNodeResponse, SetAutoUpdateParams,
    SetEnabledParams, SetModeParams, SetRoutingModeParams, SubscriptionIdParams,
    SubscriptionImportParams, SubscriptionImportResponse, SubscriptionListResponse,
    SubscriptionRefreshResponse, TestDelayParams, TestDelayResponse, TestGroupDelayParams,
    TestGroupDelayResponse, UpdateSubscriptionParams,
};
pub use crate::generated::settings::{
    AppRoutingConfig, AppRoutingMode, ProxySettingsResponse, QuicMode, SetAppRoutingParams,
    ToggleAppPackageParams, UpdateAdvancedConfigParams, UpdateSmartToggleParams,
};
