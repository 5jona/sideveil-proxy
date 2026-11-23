//! Shared domain models for SideVeil Proxy subscriptions, nodes, groups, and runtime status.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    #[default]
    Rule,
    Global,
    Direct,
}

impl ProxyMode {
    pub const fn as_mihomo_str(self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::Global => "global",
            Self::Direct => "direct",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoutingMode {
    #[default]
    Tun,
    Local,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionUserInfo {
    pub upload_bytes: u64,
    pub download_bytes: u64,
    pub total_bytes: u64,
    pub expire_epoch_secs: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionSummary {
    pub id: String,
    pub name: String,
    /// Redacted display URL (scheme + host only, never exposing secret query/token paths).
    pub display_url: Option<String>,
    pub has_remote_url: bool,
    pub node_count: usize,
    pub group_count: usize,
    pub updated_at_ms: u64,
    pub user_info: Option<SubscriptionUserInfo>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyNodeView {
    pub name: String,
    pub protocol: String,
    pub delay_ms: Option<u32>,
    pub alive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyGroupView {
    pub name: String,
    pub group_type: String,
    pub selected: String,
    pub selectable: bool,
    pub nodes: Vec<ProxyNodeView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyStatusResponse {
    pub running: bool,
    pub core_available: bool,
    pub core_version: Option<String>,
    pub proxy_mode: ProxyMode,
    pub routing_mode: RoutingMode,
    pub active_subscription_id: Option<String>,
    pub last_error: Option<String>,
    pub fallback_active: bool,
    pub mixed_port: u16,
    /// Auto-update interval in hours; 0 disables scheduled background refresh.
    pub auto_update_hours: u32,
}
