//! Persistent state models, atomic file storage helpers, and subscription schedule utilities.

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::subscription::redact_url;
use crate::types::{
    AppRoutingConfig, ProxyAdvancedConfig, ProxyMode, RoutingMode, SmartToggleConfig,
    SubscriptionSummary, SubscriptionUserInfo, sanitize_mixed_port,
};
use crate::{DEFAULT_AUTO_UPDATE_HOURS, DEFAULT_MIXED_PORT};

const STATE_FILE_NAME: &str = "state.json";
const SUBSCRIPTIONS_DIR_NAME: &str = "subscriptions";
const MS_PER_HOUR: u64 = 3_600_000;

/// Errors returned by atomic state and subscription file persistence helpers.
#[derive(Debug, thiserror::Error)]
pub enum StateError {
    /// Underlying filesystem read, write, sync, or rename error.
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    /// Persisted state JSON encoding or decoding failed.
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    /// Subscription identifier failed ASCII `[a-z0-9_-]` path-safety validation.
    #[error("invalid subscription id '{0}': only ASCII [a-z0-9_-] is allowed")]
    InvalidSubscriptionId(String),
}

/// On-disk subscription record (including the unredacted remote URL, never sent to the UI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredSubscription {
    /// Unique path-safe subscription identifier (`sub-<epoch_ms>-<seq>`).
    pub id: String,
    /// User-assigned display label.
    pub name: String,
    /// Unredacted remote subscription URL (`None` for local YAML imports).
    pub url: Option<String>,
    /// Number of proxy nodes parsed from the subscription YAML.
    pub node_count: usize,
    /// Number of strategy groups parsed from the subscription YAML.
    pub group_count: usize,
    /// Last successful import or refresh timestamp in epoch milliseconds.
    pub updated_at_ms: u64,
    /// Optional traffic and expiration metadata parsed from `Subscription-Userinfo`.
    pub user_info: Option<SubscriptionUserInfo>,
    /// Last refresh error message, if the most recent update failed.
    pub last_error: Option<String>,
}

impl StoredSubscription {
    /// Converts this persisted record into a UI-safe [`SubscriptionSummary`] with redacted URL.
    pub fn to_summary(&self) -> SubscriptionSummary {
        SubscriptionSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            display_url: self.url.as_deref().map(redact_url),
            has_remote_url: self.url.is_some(),
            node_count: self.node_count,
            group_count: self.group_count,
            updated_at_ms: self.updated_at_ms,
            user_info: self.user_info.clone(),
            last_error: self.last_error.clone(),
        }
    }
}

/// Durable daemon configuration, subscription registry, and saved node selections.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PersistedState {
    /// Whether the proxy core should be running when an active subscription exists.
    pub enabled: bool,
    /// Selected ClashMeta traffic matching mode (`rule`, `global`, or `direct`).
    pub proxy_mode: ProxyMode,
    /// Selected Android routing integration mode (`tun` or `local`).
    pub routing_mode: RoutingMode,
    /// Loopback HTTP/SOCKS5 mixed listener port.
    pub mixed_port: u16,
    /// Background subscription auto-refresh interval in hours (`0` disables auto-refresh).
    pub auto_update_hours: u32,
    /// Currently selected subscription ID, if any.
    pub active_subscription_id: Option<String>,
    /// Ordered list of stored subscription metadata records.
    pub subscriptions: Vec<StoredSubscription>,
    /// Persisted `group -> node` selections replayed on core startup and reload.
    pub selected_nodes: BTreeMap<String, String>,
    /// OpenClash-inspired Mihomo core configuration preferences.
    #[serde(default)]
    pub advanced: ProxyAdvancedConfig,
    /// OpenClash-aware smart proxy auto-toggle preferences.
    #[serde(default)]
    pub smart_toggle: SmartToggleConfig,
    /// Per-application split-tunneling preferences.
    #[serde(default)]
    pub app_routing: AppRoutingConfig,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            enabled: false,
            proxy_mode: ProxyMode::Rule,
            routing_mode: RoutingMode::Tun,
            mixed_port: DEFAULT_MIXED_PORT,
            auto_update_hours: DEFAULT_AUTO_UPDATE_HOURS,
            active_subscription_id: None,
            subscriptions: Vec::new(),
            selected_nodes: BTreeMap::new(),
            advanced: ProxyAdvancedConfig::default(),
            smart_toggle: SmartToggleConfig::default(),
            app_routing: AppRoutingConfig::default(),
        }
    }
}

impl PersistedState {
    /// Clamps persisted settings to safe bounds and synchronizes `mixed_port` with `advanced.mixed_port`.
    pub fn sanitize(&mut self) {
        self.advanced.sanitize();
        self.smart_toggle.sanitize();
        self.app_routing.sanitize();
        self.mixed_port = self.advanced.mixed_port;
    }
}

/// Atomically writes `bytes` to `path` via `<path>.tmp`, `sync_all()`, and `fs::rename`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StateError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".tmp");
    let tmp_path = PathBuf::from(tmp_os);

    {
        let mut file = File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }

    fs::rename(&tmp_path, path)?;
    Ok(())
}

/// Loads [`PersistedState`] from `<data_dir>/state.json`, returning [`PersistedState::default()`]
/// if the file does not exist yet.
pub fn load_state(data_dir: &Path) -> Result<PersistedState, StateError> {
    let path = data_dir.join(STATE_FILE_NAME);
    match fs::read_to_string(&path) {
        Ok(raw) => {
            let value: serde_json::Value = serde_json::from_str(&raw)?;
            let has_advanced = value
                .get("advanced")
                .is_some_and(serde_json::Value::is_object);
            let mut state: PersistedState = serde_json::from_value(value)?;
            if !has_advanced {
                state.advanced.mixed_port = sanitize_mixed_port(state.mixed_port);
            }
            state.sanitize();
            Ok(state)
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(PersistedState::default()),
        Err(err) => Err(StateError::Io(err)),
    }
}

/// Saves [`PersistedState`] to `<data_dir>/state.json` atomically.
pub fn save_state(data_dir: &Path, state: &PersistedState) -> Result<(), StateError> {
    let path = data_dir.join(STATE_FILE_NAME);
    let bytes = serde_json::to_vec_pretty(state)?;
    write_atomic(&path, &bytes)
}

/// Resolves the subscription YAML file path inside `<data_dir>/subscriptions/<id>.yaml`,
/// validating that `id` only contains ASCII `[a-z0-9_-]` to prevent path traversal.
pub fn subscription_yaml_path(data_dir: &Path, id: &str) -> Result<PathBuf, StateError> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
    {
        return Err(StateError::InvalidSubscriptionId(id.to_owned()));
    }
    Ok(data_dir
        .join(SUBSCRIPTIONS_DIR_NAME)
        .join(format!("{id}.yaml")))
}

/// Atomically persists a subscription's raw YAML payload.
pub fn save_subscription_yaml(data_dir: &Path, id: &str, yaml: &str) -> Result<(), StateError> {
    let path = subscription_yaml_path(data_dir, id)?;
    write_atomic(&path, yaml.as_bytes())
}

/// Reads a subscription's raw YAML payload from disk.
pub fn load_subscription_yaml(data_dir: &Path, id: &str) -> Result<String, StateError> {
    let path = subscription_yaml_path(data_dir, id)?;
    Ok(fs::read_to_string(path)?)
}

/// Removes a subscription's raw YAML file from disk if present.
pub fn remove_subscription_yaml(data_dir: &Path, id: &str) -> Result<(), StateError> {
    let path = subscription_yaml_path(data_dir, id)?;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(StateError::Io(err)),
    }
}

/// Generates a deterministic subscription ID of the form `sub-<now_ms>-<seq>`.
pub fn generate_subscription_id(now_ms: u64, seq: u32) -> String {
    format!("sub-{now_ms}-{seq}")
}

/// Returns `true` if the subscription has a remote URL, auto-update is enabled (`> 0`),
/// and at least `auto_update_hours` have elapsed since `sub.updated_at_ms`.
pub fn due_for_auto_refresh(sub: &StoredSubscription, now_ms: u64, auto_update_hours: u32) -> bool {
    auto_update_hours > 0
        && sub.url.is_some()
        && now_ms.saturating_sub(sub.updated_at_ms) >= u64::from(auto_update_hours) * MS_PER_HOUR
}
