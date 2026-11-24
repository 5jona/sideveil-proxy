//! Shared domain models for SideVeil Proxy subscriptions, nodes, groups, settings, and status.
//!
//! Wire definitions are generated from `contracts/proxy.contract.json`; this module re-exports
//! them and provides ergonomic Rust trait implementations, sanitization, and helper methods.

use crate::generated::settings::{UpdateAdvancedConfigParams, UpdateSmartToggleParams};
use crate::{DEFAULT_MIXED_PORT, DEFAULT_OPENCLASH_PORT};

pub use crate::generated::models::{
    DiagnosticCheckItem, DiagnosticStatus, ProxyGroupView, ProxyMode, ProxyNodeView, ProxyRunState,
    ProxyStatusResponse, RoutingMode, SubscriptionSummary, SubscriptionUserInfo,
};
pub use crate::generated::settings::{
    AppRoutingConfig, AppRoutingMode, CoreLogLevel, DnsEnhancedMode, ProxyAdvancedConfig,
    ProxySettingsResponse, QuicMode, SmartNetworkEnv, SmartToggleConfig, SmartToggleRuntimeState,
    TunStack,
};

/// Minimum unprivileged TCP port permitted for the local HTTP/SOCKS5 mixed listener.
pub const MIN_MIXED_PORT: u16 = 1024;
/// Minimum TCP port permitted for OpenClash external controller probing.
pub const MIN_OPENCLASH_PORT: u16 = 1;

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

#[allow(clippy::derivable_impls)]
impl Default for TunStack {
    fn default() -> Self {
        Self::Mixed
    }
}

impl TunStack {
    /// Returns the lowercase TUN stack name expected by Mihomo (`gvisor`, `system`, or `mixed`).
    pub const fn as_mihomo_str(self) -> &'static str {
        match self {
            Self::Gvisor => "gvisor",
            Self::System => "system",
            Self::Mixed => "mixed",
        }
    }
}

#[allow(clippy::derivable_impls)]
impl Default for QuicMode {
    fn default() -> Self {
        Self::Reject
    }
}

#[allow(clippy::derivable_impls)]
impl Default for AppRoutingMode {
    fn default() -> Self {
        Self::Off
    }
}

impl Default for AppRoutingConfig {
    fn default() -> Self {
        Self {
            mode: AppRoutingMode::Off,
            packages: Vec::new(),
        }
    }
}

impl AppRoutingConfig {
    /// Trims, validates, and deduplicates Android package names while preserving order.
    pub fn sanitize(&mut self) {
        self.packages = sanitize_packages(&self.packages);
    }

    /// Toggles or explicitly sets whether `package_name` is routed through the proxy.
    pub fn toggle_package(&mut self, package_name: &str, routed: Option<bool>) {
        let pkg = package_name.trim();
        if pkg.is_empty() || pkg.chars().any(char::is_whitespace) {
            return;
        }
        match self.mode {
            AppRoutingMode::Off => {
                if routed == Some(true) {
                    self.packages.retain(|p| p != pkg);
                } else {
                    self.mode = AppRoutingMode::Bypass;
                    if !self.packages.iter().any(|p| p == pkg) {
                        self.packages.push(pkg.to_owned());
                    }
                }
            }
            AppRoutingMode::Bypass => {
                // In Bypass mode, `packages` lists apps excluded from proxy (routed == false).
                let should_bypass = match routed {
                    Some(is_routed) => !is_routed,
                    None => !self.packages.iter().any(|p| p == pkg),
                };
                if should_bypass {
                    if !self.packages.iter().any(|p| p == pkg) {
                        self.packages.push(pkg.to_owned());
                    }
                } else {
                    self.packages.retain(|p| p != pkg);
                }
            }
            AppRoutingMode::Allowlist => {
                // In Allowlist mode, `packages` lists apps routed through proxy (routed == true).
                let should_route =
                    routed.unwrap_or_else(|| !self.packages.iter().any(|p| p == pkg));
                if should_route {
                    if !self.packages.iter().any(|p| p == pkg) {
                        self.packages.push(pkg.to_owned());
                    }
                } else {
                    self.packages.retain(|p| p != pkg);
                }
            }
        }
        self.sanitize();
    }
}

#[allow(clippy::derivable_impls)]
impl Default for DnsEnhancedMode {
    fn default() -> Self {
        Self::FakeIp
    }
}

impl DnsEnhancedMode {
    /// Returns the kebab-case `dns.enhanced-mode` value expected by Mihomo.
    pub const fn as_mihomo_str(self) -> &'static str {
        match self {
            Self::FakeIp => "fake-ip",
            Self::RedirHost => "redir-host",
        }
    }
}

#[allow(clippy::derivable_impls)]
impl Default for CoreLogLevel {
    fn default() -> Self {
        Self::Warning
    }
}

impl CoreLogLevel {
    /// Returns the lowercase `log-level` value expected by Mihomo.
    pub const fn as_mihomo_str(self) -> &'static str {
        match self {
            Self::Silent => "silent",
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }
}

#[allow(clippy::derivable_impls)]
impl Default for SmartNetworkEnv {
    fn default() -> Self {
        Self::Unknown
    }
}

impl Default for ProxyAdvancedConfig {
    fn default() -> Self {
        Self {
            ipv6: true,
            tun_stack: TunStack::Mixed,
            unified_delay: true,
            tcp_concurrent: true,
            dns_enhanced_mode: DnsEnhancedMode::FakeIp,
            sniff_enabled: true,
            allow_lan: false,
            log_level: CoreLogLevel::Warning,
            mixed_port: DEFAULT_MIXED_PORT,
            quic_mode: QuicMode::Reject,
        }
    }
}

impl ProxyAdvancedConfig {
    /// Clamps numeric fields to safe runtime bounds (`mixed_port` in `1024..=65535`).
    pub const fn sanitize(&mut self) {
        self.mixed_port = sanitize_mixed_port(self.mixed_port);
    }

    /// Merges a partial or full [`UpdateAdvancedConfigParams`] patch and sanitizes bounds.
    pub const fn apply_update(&mut self, patch: &UpdateAdvancedConfigParams) {
        if let Some(v) = patch.ipv6 {
            self.ipv6 = v;
        }
        if let Some(v) = patch.tun_stack {
            self.tun_stack = v;
        }
        if let Some(v) = patch.unified_delay {
            self.unified_delay = v;
        }
        if let Some(v) = patch.tcp_concurrent {
            self.tcp_concurrent = v;
        }
        if let Some(v) = patch.dns_enhanced_mode {
            self.dns_enhanced_mode = v;
        }
        if let Some(v) = patch.sniff_enabled {
            self.sniff_enabled = v;
        }
        if let Some(v) = patch.allow_lan {
            self.allow_lan = v;
        }
        if let Some(v) = patch.log_level {
            self.log_level = v;
        }
        if let Some(v) = patch.mixed_port {
            self.mixed_port = v;
        }
        if let Some(v) = patch.quic_mode {
            self.quic_mode = v;
        }
        self.sanitize();
    }
}

impl Default for SmartToggleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            trusted_ssids: Vec::new(),
            probe_openclash: true,
            openclash_port: DEFAULT_OPENCLASH_PORT,
            auto_disable_on_lan: true,
            auto_enable_outside_lan: true,
        }
    }
}

impl SmartToggleConfig {
    /// Sanitizes `openclash_port` (`1..=65535`) and trims/deduplicates `trusted_ssids`.
    pub fn sanitize(&mut self) {
        self.openclash_port = sanitize_openclash_port(self.openclash_port);
        self.trusted_ssids = sanitize_ssids(&self.trusted_ssids);
    }

    /// Merges a partial or full [`UpdateSmartToggleParams`] patch and sanitizes values.
    pub fn apply_update(&mut self, patch: &UpdateSmartToggleParams) {
        if let Some(v) = patch.enabled {
            self.enabled = v;
        }
        if let Some(ref ssids) = patch.trusted_ssids {
            self.trusted_ssids.clone_from(ssids);
        }
        if let Some(v) = patch.probe_openclash {
            self.probe_openclash = v;
        }
        if let Some(v) = patch.openclash_port {
            self.openclash_port = v;
        }
        if let Some(v) = patch.auto_disable_on_lan {
            self.auto_disable_on_lan = v;
        }
        if let Some(v) = patch.auto_enable_outside_lan {
            self.auto_enable_outside_lan = v;
        }
        self.sanitize();
    }
}

impl Default for SmartToggleRuntimeState {
    fn default() -> Self {
        Self {
            environment: SmartNetworkEnv::Unknown,
            current_ssid: None,
            auto_paused: false,
            reason: None,
        }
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

/// Sanitizes a mixed listener port into `1024..=65535` (falling back to [`DEFAULT_MIXED_PORT`] on `0`).
pub const fn sanitize_mixed_port(port: u16) -> u16 {
    if port == 0 {
        DEFAULT_MIXED_PORT
    } else if port < MIN_MIXED_PORT {
        MIN_MIXED_PORT
    } else {
        port
    }
}

/// Sanitizes an OpenClash external controller port into `1..=65535` (falling back to [`DEFAULT_OPENCLASH_PORT`] on `0`).
pub const fn sanitize_openclash_port(port: u16) -> u16 {
    if port < MIN_OPENCLASH_PORT {
        DEFAULT_OPENCLASH_PORT
    } else {
        port
    }
}

/// Trims whitespace, discards empty entries, and deduplicates SSIDs while preserving order.
pub fn sanitize_ssids(raw: &[String]) -> Vec<String> {
    let mut cleaned = Vec::with_capacity(raw.len());
    for entry in raw {
        let trimmed = entry.trim();
        if !trimmed.is_empty() && !cleaned.iter().any(|existing: &String| existing == trimmed) {
            cleaned.push(trimmed.to_owned());
        }
    }
    cleaned
}

/// Trims whitespace, discards empty or invalid entries, and deduplicates Android package names.
pub fn sanitize_packages(raw: &[String]) -> Vec<String> {
    let mut cleaned = Vec::with_capacity(raw.len());
    for entry in raw {
        let trimmed = entry.trim();
        if !trimmed.is_empty()
            && !trimmed.chars().any(char::is_whitespace)
            && !cleaned.iter().any(|existing: &String| existing == trimmed)
        {
            cleaned.push(trimmed.to_owned());
        }
    }
    cleaned
}
