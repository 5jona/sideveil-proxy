//! Single source of truth for JSON-RPC 2.0 method constants, DTOs, and event names
//! shared between `sideveil-proxy-daemon` and the SideVeil Proxy WebUI.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::types::{ProxyGroupView, ProxyMode, RoutingMode, SubscriptionSummary};

pub mod methods {
    pub const PROXY_GET_STATUS: &str = "proxy.getStatus";
    pub const PROXY_SET_ENABLED: &str = "proxy.setEnabled";
    pub const PROXY_SET_MODE: &str = "proxy.setMode";
    pub const PROXY_SET_ROUTING_MODE: &str = "proxy.setRoutingMode";
    pub const PROXY_SET_AUTO_UPDATE: &str = "proxy.setAutoUpdate";
    pub const PROXY_ROLLBACK_NETWORK: &str = "proxy.rollbackNetwork";

    pub const SUBSCRIPTION_LIST: &str = "subscription.list";
    pub const SUBSCRIPTION_IMPORT: &str = "subscription.import";
    pub const SUBSCRIPTION_REFRESH: &str = "subscription.refresh";
    pub const SUBSCRIPTION_SELECT: &str = "subscription.select";
    pub const SUBSCRIPTION_DELETE: &str = "subscription.delete";

    pub const NODES_LIST: &str = "nodes.list";
    pub const NODES_SELECT: &str = "nodes.select";
    pub const NODES_TEST_DELAY: &str = "nodes.testDelay";
    pub const NODES_TEST_GROUP_DELAY: &str = "nodes.testGroupDelay";
}

pub mod events {
    pub const STATUS_CHANGED: &str = "proxy.statusChanged";
    pub const GROUPS_UPDATED: &str = "proxy.groupsUpdated";
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetEnabledParams {
    pub enabled: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetModeParams {
    pub mode: ProxyMode,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetRoutingModeParams {
    pub routing_mode: RoutingMode,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetAutoUpdateParams {
    pub hours: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionListResponse {
    pub subscriptions: Vec<SubscriptionSummary>,
    pub active_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionImportParams {
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub raw_yaml: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionImportResponse {
    pub subscription: SubscriptionSummary,
    pub active_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionIdParams {
    pub id: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionRefreshResponse {
    pub subscription: SubscriptionSummary,
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodesListResponse {
    pub groups: Vec<ProxyGroupView>,
    #[serde(default = "default_true")]
    pub live: bool,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectNodeParams {
    pub group: String,
    pub node: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectNodeResponse {
    pub group: String,
    pub selected: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestDelayParams {
    pub node: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub timeout_ms: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestDelayResponse {
    pub node: String,
    pub delay_ms: Option<u32>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestGroupDelayParams {
    pub group: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub timeout_ms: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestGroupDelayResponse {
    pub group: String,
    pub delays: BTreeMap<String, Option<u32>>,
}
