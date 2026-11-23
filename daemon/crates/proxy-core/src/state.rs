//! Persistent state models, atomic file storage helpers, and subscription schedule utilities.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::subscription::redact_url;
use crate::types::{ProxyMode, RoutingMode, SubscriptionSummary, SubscriptionUserInfo};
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
    pub id: String,
    pub name: String,
    pub url: Option<String>,
    pub node_count: usize,
    pub group_count: usize,
    pub updated_at_ms: u64,
    pub user_info: Option<SubscriptionUserInfo>,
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
    pub enabled: bool,
    pub proxy_mode: ProxyMode,
    pub routing_mode: RoutingMode,
    pub mixed_port: u16,
    pub auto_update_hours: u32,
    pub active_subscription_id: Option<String>,
    pub subscriptions: Vec<StoredSubscription>,
    pub selected_nodes: BTreeMap<String, String>,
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
        }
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
        Ok(raw) => Ok(serde_json::from_str(&raw)?),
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    fn temp_test_dir() -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "sideveil-proxy-core-state-test-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    fn sample_stored_sub(url: Option<&str>, updated_at_ms: u64) -> StoredSubscription {
        StoredSubscription {
            id: generate_subscription_id(1_700_000_000_000, 1),
            name: "ExampleSub".to_owned(),
            url: url.map(str::to_owned),
            node_count: 3,
            group_count: 1,
            updated_at_ms,
            user_info: None,
            last_error: None,
        }
    }

    #[test]
    fn atomic_state_and_yaml_round_trip() {
        let dir = temp_test_dir();

        assert_eq!(
            load_state(&dir).expect("default when absent"),
            PersistedState::default()
        );

        let sub = sample_stored_sub(
            Some("https://sub.example.invalid/api/v1/client/subscribe?token=secret"),
            1_700_000_000_000,
        );
        let mut selected_nodes = BTreeMap::new();
        selected_nodes.insert("PROXY".to_owned(), "Node-01".to_owned());
        let state = PersistedState {
            enabled: true,
            proxy_mode: ProxyMode::Global,
            routing_mode: RoutingMode::Local,
            mixed_port: 7891,
            auto_update_hours: 12,
            active_subscription_id: Some(sub.id.clone()),
            subscriptions: vec![sub.clone()],
            selected_nodes,
        };

        save_state(&dir, &state).expect("save state");
        let loaded = load_state(&dir).expect("load saved state");
        assert_eq!(loaded, state);

        save_subscription_yaml(&dir, &sub.id, "proxies: []\n").expect("save sub yaml");
        assert_eq!(
            load_subscription_yaml(&dir, &sub.id).expect("load sub yaml"),
            "proxies: []\n"
        );
        remove_subscription_yaml(&dir, &sub.id).expect("remove sub yaml");
        assert!(load_subscription_yaml(&dir, &sub.id).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn subscription_yaml_path_rejects_traversal_and_invalid_chars() {
        let dir = Path::new("/tmp/sideveil-test");
        assert!(subscription_yaml_path(dir, "sub-1700000000-0_ok").is_ok());
        assert!(subscription_yaml_path(dir, "").is_err());
        assert!(subscription_yaml_path(dir, "../etc/passwd").is_err());
        assert!(subscription_yaml_path(dir, "sub/evil").is_err());
        assert!(subscription_yaml_path(dir, "sub..id").is_err());
        assert!(subscription_yaml_path(dir, "UPPERCASE").is_err());
    }

    #[test]
    fn due_for_auto_refresh_checks_boundaries() {
        let base_ms = 1_000_000;
        let remote = sample_stored_sub(
            Some("https://sub.example.invalid/subscribe?token=secret"),
            base_ms,
        );
        let local = sample_stored_sub(None, base_ms);
        let due_at = base_ms + 24 * MS_PER_HOUR;

        assert!(!due_for_auto_refresh(&remote, due_at, 0));
        assert!(!due_for_auto_refresh(&local, due_at, 24));
        assert!(!due_for_auto_refresh(&remote, due_at - 1, 24));
        assert!(due_for_auto_refresh(&remote, due_at, 24));
    }

    #[test]
    fn to_summary_redacts_url() {
        let sub = sample_stored_sub(
            Some("https://user:pass@sub.example.invalid:8443/api/v1/subscribe?token=secret"),
            12345,
        );
        let summary = sub.to_summary();
        assert_eq!(
            summary.display_url.as_deref(),
            Some("https://sub.example.invalid:8443")
        );
        assert!(summary.has_remote_url);

        let local_summary = sample_stored_sub(None, 12345).to_summary();
        assert!(local_summary.display_url.is_none());
        assert!(!local_summary.has_remote_url);
    }
}
