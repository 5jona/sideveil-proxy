//! Shared domain models for SideVeil Proxy subscriptions, nodes, groups, and runtime status.
//!
//! Wire definitions are generated from `contracts/proxy.contract.json`; this module re-exports
//! them and provides ergonomic Rust trait implementations and helper methods.

pub use crate::generated::models::{
    ProxyGroupView, ProxyMode, ProxyNodeView, ProxyRunState, ProxyStatusResponse, RoutingMode,
    SubscriptionSummary, SubscriptionUserInfo,
};

#[allow(clippy::derivable_impls)]
impl Default for ProxyMode {
    fn default() -> Self {
        Self::Rule
    }
}

impl ProxyMode {
    /// Returns the lowercase mode string expected by the Mihomo configuration and REST API.
    pub const fn as_mihomo_str(self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::Global => "global",
            Self::Direct => "direct",
        }
    }
}

#[allow(clippy::derivable_impls)]
impl Default for RoutingMode {
    fn default() -> Self {
        Self::Tun
    }
}

#[allow(clippy::derivable_impls)]
impl Default for ProxyRunState {
    fn default() -> Self {
        Self::Stopped
    }
}

impl ProxyStatusResponse {
    /// Derives the high-level [`ProxyRunState`] from running and fallback flags.
    pub const fn run_state(&self) -> ProxyRunState {
        if self.fallback_active {
            ProxyRunState::Fallback
        } else if self.running {
            ProxyRunState::Running
        } else {
            ProxyRunState::Stopped
        }
    }
}
