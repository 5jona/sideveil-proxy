//! In-memory runtime state slot guarded by `ProxyController::inner`.

use std::time::Instant;

use proxy_core::rpc::{ProxySettingsResponse, SubscriptionListResponse};
use proxy_core::state::{PersistedState, StoredSubscription};
use proxy_core::types::{ProxyStatusResponse, SmartToggleRuntimeState};
use sideveil_protocol::sensor::NetworkContextSnapshot;

use super::error::{ControllerError, ControllerResult};
use crate::mihomo_api::MihomoApiClient;
use crate::mihomo_proc::ManagedMihomo;
use crate::routing::RoutingApplyConfig;
use crate::smart_toggle::ActiveNetworkFingerprint;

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
    pub(super) fallback_active: bool,
    pub(super) smart_state: SmartToggleRuntimeState,
    pub(super) last_network_context: Option<NetworkContextSnapshot>,
    pub(super) last_active_network: Option<ActiveNetworkFingerprint>,
    pub(super) manual_override: bool,
    pub(super) last_traffic_sample: Option<(Instant, u64, u64)>,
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
            fallback_active: false,
            smart_state: SmartToggleRuntimeState::default(),
            last_network_context: None,
            last_active_network: None,
            manual_override: false,
            last_traffic_sample: None,
        }
    }

    pub(super) fn snapshot_status(&self, core_available: bool) -> ProxyStatusResponse {
        ProxyStatusResponse {
            running: self.proc.is_some(),
            core_available,
            core_version: self.core_version.clone(),
            proxy_mode: self.state.proxy_mode,
            routing_mode: self.state.routing_mode,
            active_subscription_id: self.state.active_subscription_id.clone(),
            last_error: self.last_error.clone(),
            fallback_active: self.fallback_active,
            mixed_port: self.state.mixed_port,
            auto_update_hours: self.state.auto_update_hours,
        }
    }

    pub(super) fn snapshot_settings(&self) -> ProxySettingsResponse {
        ProxySettingsResponse {
            advanced: self.state.advanced.clone(),
            smart_toggle: self.state.smart_toggle.clone(),
            smart_state: self.smart_state.clone(),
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
