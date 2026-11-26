//! Bounded-concurrency group delay probing for mobile networks.
//!
//! Mihomo's native `/group/{group}/delay` fires TLS/TCP handshakes for every node
//! in a strategy group simultaneously, causing severe handshake congestion on
//! mobile links with 80+ nodes. Probing members through `/proxies/{node}/delay`
//! with a bounded semaphore keeps latency readings accurate while completing quickly.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::views::RawProxyEntry;
use super::{MihomoApiClient, MihomoApiError};

/// Maximum concurrent per-node delay probes during a batched group test.
pub(super) const GROUP_DELAY_CONCURRENCY: usize = 10;

/// Upper bound for per-node timeout during batched group tests to keep total duration snappy.
pub(super) const BATCH_NODE_TIMEOUT_MAX_MS: u32 = 3_500;

/// Overall wall-clock budget for a batched group test (stays safely below 30s IPC timeouts).
const GROUP_BATCH_BUDGET: Duration = Duration::from_secs(24);

/// Returns `true` for ClashMeta built-in pseudo-targets that do not represent proxy nodes.
pub(super) fn is_builtin_non_proxy(name: &str, proxy_type: Option<&str>) -> bool {
    if matches!(
        name,
        "DIRECT" | "REJECT" | "REJECT-DROP" | "PASS" | "COMPATIBLE"
    ) {
        return true;
    }
    proxy_type.is_some_and(|kind| {
        kind.eq_ignore_ascii_case("Direct")
            || kind.eq_ignore_ascii_case("Reject")
            || kind.eq_ignore_ascii_case("RejectDrop")
            || kind.eq_ignore_ascii_case("Pass")
            || kind.eq_ignore_ascii_case("Compatible")
    })
}

/// Extracts ordered, deduplicated testable member names for `group` from `/proxies`.
///
/// Returns `None` when `group` does not exist or has no declared members, signaling
/// callers to fall back to Mihomo's `/group/{group}/delay` endpoint.
pub(super) fn select_testable_members(
    proxies: &HashMap<String, RawProxyEntry>,
    group: &str,
) -> Option<Vec<String>> {
    let entry = proxies.get(group)?;
    if entry.all.is_empty() {
        return None;
    }
    let mut seen: HashSet<&str> = HashSet::with_capacity(entry.all.len());
    let mut members = Vec::with_capacity(entry.all.len());
    for member in &entry.all {
        if !seen.insert(member.as_str()) {
            continue;
        }
        let kind = proxies.get(member).map(|p| p.proxy_type.as_str());
        if is_builtin_non_proxy(member, kind) {
            continue;
        }
        members.push(member.clone());
    }
    Some(members)
}

impl MihomoApiClient {
    /// Probes latency across selectable nodes in `group` using bounded concurrency
    /// (`GROUP_DELAY_CONCURRENCY` concurrent `/proxies/{node}/delay` requests) to avoid
    /// mobile TLS burst spikes, falling back to `/group/{group}/delay` if group metadata
    /// is unavailable.
    pub async fn test_group_delay_batched(
        &self,
        group: &str,
        test_url: &str,
        timeout_ms: u32,
    ) -> Result<BTreeMap<String, Option<u32>>, MihomoApiError> {
        let Ok(proxies) = self.fetch_raw_proxies().await else {
            return self.test_group_delay(group, test_url, timeout_ms).await;
        };
        let Some(members) = select_testable_members(&proxies, group) else {
            return self.test_group_delay(group, test_url, timeout_ms).await;
        };
        if members.is_empty() {
            return Ok(BTreeMap::new());
        }
        Ok(self
            .probe_members_bounded(members, test_url, timeout_ms, GROUP_DELAY_CONCURRENCY)
            .await)
    }

    pub(super) async fn probe_members_bounded(
        &self,
        members: Vec<String>,
        test_url: &str,
        timeout_ms: u32,
        concurrency: usize,
    ) -> BTreeMap<String, Option<u32>> {
        let node_timeout = timeout_ms.min(BATCH_NODE_TIMEOUT_MAX_MS);
        let sem = Arc::new(Semaphore::new(concurrency.max(1)));
        let mut join_set = JoinSet::new();
        let mut results = BTreeMap::new();
        for member in &members {
            results.insert(member.clone(), None);
        }

        let deadline = Instant::now() + GROUP_BATCH_BUDGET;
        for member in members {
            let Ok(Ok(permit)) =
                tokio::time::timeout_at(deadline, Arc::clone(&sem).acquire_owned()).await
            else {
                break;
            };
            let client = self.clone();
            let url = test_url.to_owned();
            join_set.spawn(async move {
                let _permit = permit;
                let delay = client
                    .test_node_delay(&member, &url, node_timeout)
                    .await
                    .ok()
                    .flatten();
                (member, delay)
            });
        }

        while let Ok(Some(joined)) = tokio::time::timeout_at(deadline, join_set.join_next()).await {
            if let Ok((member, delay)) = joined {
                results.insert(member, delay);
            }
        }
        join_set.abort_all();
        results
    }
}
