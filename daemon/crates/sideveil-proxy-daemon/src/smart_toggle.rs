//! OpenClash-aware network environment detection and smart proxy auto-toggle state machine.

mod probe;
#[cfg(test)]
mod tests;

use std::net::IpAddr;

use proxy_core::types::{SmartNetworkEnv, SmartToggleConfig};
use sideveil_protocol::sensor::{NetworkContextSnapshot, NetworkTransportKind};

#[cfg(test)]
pub(crate) use self::probe::{
    is_clash_version_json, parse_default_ipv4_gateway, probe_openclash_gateway,
};
use self::probe::{read_default_ipv4_gateway, try_probe_openclash};

/// Concrete lifecycle action emitted by [`decide_smart_action`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SmartToggleAction {
    /// Leave the current Mihomo runtime state unchanged.
    None,
    /// Pause the running proxy because a trusted LAN or OpenClash gateway was detected.
    PauseProxy,
    /// Resume a previously auto-paused proxy after leaving the trusted LAN.
    ResumeProxy,
}

/// Normalized fingerprint of the active physical network used to detect substantive transitions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ActiveNetworkFingerprint {
    /// Active Android transport (`Wifi`, `Cellular`, `Ethernet`, etc.).
    pub(crate) transport: NetworkTransportKind,
    /// Normalized default gateway IP string when known.
    pub(crate) gateway: Option<String>,
    /// Normalized Wi-Fi SSID when known.
    pub(crate) ssid: Option<String>,
}

/// Previous classified smart-toggle environment and physical network fingerprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreviousSmartContext {
    pub(crate) environment: SmartNetworkEnv,
    pub(crate) fingerprint: ActiveNetworkFingerprint,
}

/// Snapshot of a single network environment evaluation pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DetectedNetwork {
    /// Classified environment category.
    pub(crate) environment: SmartNetworkEnv,
    /// Normalized current Wi-Fi SSID when known.
    pub(crate) current_ssid: Option<String>,
    /// Normalized active network fingerprint for switch detection and connection flushing.
    pub(crate) fingerprint: ActiveNetworkFingerprint,
    /// Human-readable English diagnostic reason for logs and UI status details.
    pub(crate) reason: String,
}

/// Returns `true` only when transitioning between two *known* and *different* environments/SSIDs,
/// preventing `Unknown -> TrustedWifi` from clearing a user's manual override at startup.
pub(crate) fn should_reset_manual_override(
    prev_env: SmartNetworkEnv,
    prev_ssid: Option<&str>,
    next_env: SmartNetworkEnv,
    next_ssid: Option<&str>,
) -> bool {
    if prev_env == SmartNetworkEnv::Unknown || next_env == SmartNetworkEnv::Unknown {
        return false;
    }
    prev_env != next_env || prev_ssid != next_ssid
}

/// Returns `true` when the underlying physical network substantively switched (e.g. Wi-Fi <-> 5G,
/// different gateway, or different Wi-Fi SSID) so stale proxy connections should be flushed.
pub(crate) fn is_substantive_network_switch(
    prev: Option<&ActiveNetworkFingerprint>,
    next: &ActiveNetworkFingerprint,
) -> bool {
    if next.transport == NetworkTransportKind::None {
        return false;
    }
    let Some(prev) = prev else {
        return false;
    };
    if prev.transport != next.transport {
        return true;
    }
    if let (Some(pg), Some(ng)) = (prev.gateway.as_deref(), next.gateway.as_deref())
        && pg != ng
    {
        return true;
    }
    if let (Some(ps), Some(ns)) = (prev.ssid.as_deref(), next.ssid.as_deref())
        && ps != ns
    {
        return true;
    }
    false
}

/// Pure smart-toggle decision function respecting user manual overrides and LAN/external rules.
pub(crate) fn decide_smart_action(
    cfg: &SmartToggleConfig,
    env: SmartNetworkEnv,
    is_running: bool,
    auto_paused: bool,
    manual_override: bool,
) -> SmartToggleAction {
    if !cfg.enabled || manual_override {
        return SmartToggleAction::None;
    }

    match env {
        SmartNetworkEnv::Openclash | SmartNetworkEnv::TrustedWifi
            if cfg.auto_disable_on_lan && is_running =>
        {
            SmartToggleAction::PauseProxy
        }
        SmartNetworkEnv::External if cfg.auto_enable_outside_lan && auto_paused && !is_running => {
            SmartToggleAction::ResumeProxy
        }
        _ => SmartToggleAction::None,
    }
}

/// Normalizes an Android Wi-Fi SSID string by stripping quotes and filtering sentinel values.
pub(crate) fn normalize_ssid(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    let unquoted = trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(trimmed)
        .trim();
    if unquoted.is_empty() || unquoted.eq_ignore_ascii_case("<unknown ssid>") {
        return None;
    }
    Some(unquoted.to_owned())
}

/// Classifies the current network environment using Hub context, optional OpenClash probing,
/// and previous Wi-Fi state to avoid transient `ssid == None` false transitions.
pub(crate) async fn detect_network_environment(
    cfg: &SmartToggleConfig,
    net_ctx: Option<&NetworkContextSnapshot>,
    prev_ctx: Option<&PreviousSmartContext>,
) -> DetectedNetwork {
    let current_ssid = normalize_ssid(net_ctx.and_then(|c| c.ssid.as_deref()));
    let transport = net_ctx.map_or(NetworkTransportKind::None, |c| c.transport);
    let mut gateway = normalize_gateway(net_ctx.and_then(|c| c.gateway.as_deref()));
    if gateway.is_none()
        && transport == NetworkTransportKind::Wifi
        && current_ssid.is_none()
        && prev_ctx.is_some()
    {
        gateway = read_default_ipv4_gateway().await.map(|ip| ip.to_string());
    }

    let make =
        |environment, ssid: Option<String>, gw: Option<String>, reason: String| DetectedNetwork {
            environment,
            current_ssid: ssid.clone(),
            fingerprint: ActiveNetworkFingerprint {
                transport,
                gateway: gw,
                ssid,
            },
            reason,
        };
    match transport {
        NetworkTransportKind::Cellular => make(
            SmartNetworkEnv::External,
            None,
            gateway,
            "Cellular network active".to_owned(),
        ),
        NetworkTransportKind::Wifi
        | NetworkTransportKind::Ethernet
        | NetworkTransportKind::Other => {
            if let Some(reason) = try_probe_openclash(cfg, net_ctx).await {
                return make(SmartNetworkEnv::Openclash, current_ssid, gateway, reason);
            }
            if let Some(ref ssid) = current_ssid
                && cfg.trusted_ssids.iter().any(|trusted| trusted == ssid)
            {
                let reason = format!("Trusted Wi-Fi matched ({ssid})");
                return make(SmartNetworkEnv::TrustedWifi, current_ssid, gateway, reason);
            }
            if transport == NetworkTransportKind::Wifi
                && current_ssid.is_none()
                && let Some(prev) = prev_ctx
                && prev.environment != SmartNetworkEnv::Unknown
                && prev.fingerprint.transport == NetworkTransportKind::Wifi
                && gateway.is_some()
                && prev.fingerprint.gateway == gateway
            {
                return make(
                    prev.environment,
                    prev.fingerprint.ssid.clone(),
                    gateway,
                    "Wi-Fi SSID temporarily unavailable on unchanged gateway".to_owned(),
                );
            }
            make(
                SmartNetworkEnv::External,
                current_ssid,
                gateway,
                "External Wi-Fi or untrusted network".to_owned(),
            )
        }
        NetworkTransportKind::None => {
            if net_ctx.is_none()
                && let Some(reason) = try_probe_openclash(cfg, None).await
            {
                return make(SmartNetworkEnv::Openclash, None, gateway, reason);
            }
            make(
                SmartNetworkEnv::Unknown,
                None,
                gateway,
                "Waiting for network context".to_owned(),
            )
        }
    }
}

fn normalize_gateway(raw: Option<&str>) -> Option<String> {
    let ip = raw?.trim().parse::<IpAddr>().ok()?;
    if ip.is_unspecified() || ip.is_loopback() {
        return None;
    }
    Some(ip.to_string())
}
