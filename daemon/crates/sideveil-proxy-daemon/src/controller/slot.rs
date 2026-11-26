//! In-memory runtime state slot guarded by `ProxyController::inner`.

use std::sync::Arc;
use std::time::{Instant, SystemTime};

use proxy_core::rpc::{ProxySettingsResponse, SubscriptionListResponse};
use proxy_core::state::{PersistedState, StoredSubscription};
use proxy_core::types::ProxyStatusResponse;
use sideveil_protocol::sensor::{NetworkContextSnapshot, NetworkTransportKind};

use super::error::{ControllerError, ControllerResult};
use crate::mihomo_api::{MihomoApiClient, RawConnectionsResp};
use crate::mihomo_proc::ManagedMihomo;
use crate::routing::RoutingApplyConfig;

/// Minimal physical network identity used solely to flush stale connections on transport switches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NetworkSwitchKey {
    transport: NetworkTransportKind,
    gateway: Option<String>,
    ssid: Option<String>,
}

impl NetworkSwitchKey {
    pub(super) fn from_snapshot(snap: &NetworkContextSnapshot) -> Option<Self> {
        if snap.transport == NetworkTransportKind::None {
            return None;
        }
        let gateway = snap
            .gateway
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let ssid = snap
            .ssid
            .as_deref()
            .map(str::trim)
            .map(|s| s.trim_matches('"').trim())
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("<unknown ssid>"))
            .map(str::to_owned);
        Some(Self {
            transport: snap.transport,
            gateway,
            ssid,
        })
    }

    pub(super) fn switched_from(&self, prev: &Self) -> bool {
        if self.transport != prev.transport {
            return true;
        }
        if let (Some(a), Some(b)) = (&prev.gateway, &self.gateway)
            && a != b
        {
            return true;
        }
        if let (Some(a), Some(b)) = (&prev.ssid, &self.ssid)
            && a != b
        {
            return true;
        }
        false
    }
}

/// Short-lived shared snapshot of Mihomo's `GET /connections` response.
#[derive(Debug)]
pub(super) struct CachedConnectionsSnapshot {
    pub(super) generation: Option<u64>,
    pub(super) fetched_at: Instant,
    pub(super) raw: Arc<RawConnectionsResp>,
}

/// Cached `extract_group_order` result keyed by subscription ID and YAML file metadata.
#[derive(Debug, Clone)]
pub(super) struct CachedGroupOrder {
    pub(super) sub_id: String,
    pub(super) yaml_len: u64,
    pub(super) yaml_mtime: Option<SystemTime>,
    pub(super) order: Vec<String>,
}

/// Mutable in-memory runtime slot guarded by [`super::ProxyController::inner`].
#[derive(Debug)]
pub(super) struct RuntimeSlot {
    pub(super) state: PersistedState,
    pub(super) proc: Option<ManagedMihomo>,
    pub(super) proc_generation: Option<u64>,
    pub(super) next_generation: u64,
    pub(super) api: Option<MihomoApiClient>,
    pub(super) controller_secret: Option<String>,
    pub(super) core_version: Option<String>,
    pub(super) last_error: Option<String>,
    pub(super) last_network_key: Option<NetworkSwitchKey>,
    pub(super) last_traffic_sample: Option<(Instant, u64, u64)>,
    pub(super) group_order_cache: Option<CachedGroupOrder>,
}

impl RuntimeSlot {
    pub(super) fn new(state: PersistedState) -> Self {
        Self {
            state,
            proc: None,
            proc_generation: None,
            next_generation: 0,
            api: None,
            controller_secret: None,
            core_version: None,
            last_error: None,
            last_network_key: None,
            last_traffic_sample: None,
            group_order_cache: None,
        }
    }

    pub(super) fn snapshot_status(&self, core_available: bool) -> ProxyStatusResponse {
        ProxyStatusResponse {
            running: self.proc.is_some(),
            core_available,
            core_version: self.core_version.clone(),
            proxy_mode: self.state.proxy_mode,
            active_subscription_id: self.state.active_subscription_id.clone(),
            last_error: self.last_error.clone(),
            mixed_port: self.state.mixed_port,
            auto_update_hours: self.state.auto_update_hours,
        }
    }

    pub(super) fn snapshot_settings(&self) -> ProxySettingsResponse {
        ProxySettingsResponse {
            advanced: self.state.advanced.clone(),
            app_routing: self.state.app_routing.clone(),
        }
    }

    pub(super) fn routing_apply_config(&self) -> RoutingApplyConfig {
        RoutingApplyConfig {
            ipv6_enabled: self.state.advanced.ipv6,
            quic_mode: self.state.advanced.quic_mode,
            app_routing: self.state.app_routing.clone(),
        }
    }

    pub(super) fn subscription_list_response(&self) -> SubscriptionListResponse {
        SubscriptionListResponse {
            subscriptions: self
                .state
                .subscriptions
                .iter()
                .map(StoredSubscription::to_summary)
                .collect(),
            active_id: self.state.active_subscription_id.clone(),
        }
    }

    pub(super) fn remote_sub_url(&self, id: &str) -> ControllerResult<String> {
        let sub = self
            .state
            .subscriptions
            .iter()
            .find(|s| s.id == id)
            .ok_or(ControllerError::SubscriptionNotFound)?;
        sub.url
            .clone()
            .ok_or(ControllerError::NoRemoteSubscriptionUrl)
    }
}
