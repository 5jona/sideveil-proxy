//! Strategy group and connection view builders plus URL path-segment encoding
//! for Mihomo External Controller REST responses.

use std::collections::HashMap;
use std::fmt::Write as _;

use proxy_core::rpc::{ListConnectionsResponse, ProxyConnectionItem};
use proxy_core::types::{ProxyGroupView, ProxyNodeView};
use serde::Deserialize;

/// Raw proxy or strategy group entry decoded from Mihomo's `GET /proxies` map.
#[derive(Debug, Deserialize)]
pub(super) struct RawProxyEntry {
    pub(super) name: String,
    #[serde(rename = "type")]
    pub(super) proxy_type: String,
    #[serde(default)]
    pub(super) now: Option<String>,
    #[serde(default)]
    pub(super) all: Vec<String>,
    #[serde(default)]
    pub(super) alive: bool,
    #[serde(default)]
    pub(super) history: Vec<DelayHistoryItem>,
}

/// Single latency history point from Mihomo's proxy status object.
#[derive(Debug, Deserialize)]
pub(super) struct DelayHistoryItem {
    pub(super) delay: u32,
}

/// Raw snapshot returned by Mihomo's `GET /connections` endpoint.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawConnectionsResp {
    #[serde(default)]
    pub download_total: u64,
    #[serde(default)]
    pub upload_total: u64,
    #[serde(default)]
    pub connections: Option<Vec<RawConnectionEntry>>,
}

/// Single active connection entry returned by Mihomo's `GET /connections`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawConnectionEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub metadata: RawConnectionMetadata,
    #[serde(default)]
    pub upload: u64,
    #[serde(default)]
    pub download: u64,
    #[serde(default)]
    pub start: String,
    #[serde(default)]
    pub chains: Vec<String>,
    #[serde(default)]
    pub rule: String,
    #[serde(default)]
    pub rule_payload: String,
}

/// Connection metadata block inside [`RawConnectionEntry`].
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawConnectionMetadata {
    #[serde(default)]
    pub network: String,
    #[serde(default)]
    pub host: String,
    #[serde(rename = "destinationIP", default)]
    pub destination_ip: String,
    #[serde(default)]
    pub destination_port: String,
}

/// Converts Mihomo's raw `/proxies` table into sorted [`ProxyGroupView`] records,
/// prioritizing `GLOBAL` first when `include_global` is enabled, followed by subscription
/// YAML declaration order (`group_order`) and alphabetical fallback.
pub(super) fn build_group_views(
    proxies: &HashMap<String, RawProxyEntry>,
    group_order: &[String],
    include_global: bool,
) -> Vec<ProxyGroupView> {
    let mut order_index: HashMap<&str, usize> = HashMap::with_capacity(group_order.len());
    for (idx, name) in group_order.iter().enumerate() {
        order_index.entry(name.as_str()).or_insert(idx);
    }

    let mut groups: Vec<ProxyGroupView> = proxies
        .values()
        .filter(|entry| !entry.all.is_empty() && (include_global || entry.name != "GLOBAL"))
        .map(|entry| {
            let nodes = entry
                .all
                .iter()
                .map(|member| {
                    if let Some(target) = proxies.get(member) {
                        let delay_ms = target.history.last().map(|h| h.delay).filter(|&d| d > 0);
                        ProxyNodeView {
                            name: target.name.clone(),
                            protocol: target.proxy_type.clone(),
                            delay_ms,
                            alive: target.alive || delay_ms.is_some(),
                        }
                    } else {
                        ProxyNodeView {
                            name: member.clone(),
                            protocol: "Unknown".to_owned(),
                            delay_ms: None,
                            alive: false,
                        }
                    }
                })
                .collect();
            ProxyGroupView {
                name: entry.name.clone(),
                group_type: entry.proxy_type.clone(),
                selected: entry.now.clone().unwrap_or_default(),
                selectable: entry.proxy_type == "Selector",
                nodes,
            }
        })
        .collect();
    groups.sort_by(|a, b| {
        let global_a = u8::from(a.name != "GLOBAL");
        let global_b = u8::from(b.name != "GLOBAL");
        let rank_a = order_index
            .get(a.name.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        let rank_b = order_index
            .get(b.name.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        global_a
            .cmp(&global_b)
            .then_with(|| rank_a.cmp(&rank_b))
            .then_with(|| a.name.cmp(&b.name))
    });
    groups
}

/// Converts raw Mihomo `/connections` payload into a filtered, sorted, and capped response.
pub fn summarize_connections(
    raw: &RawConnectionsResp,
    search: Option<&str>,
    limit: usize,
) -> ListConnectionsResponse {
    let needle = search
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let entries = raw.connections.as_deref().unwrap_or(&[]);
    let total_count = u32::try_from(entries.len()).unwrap_or(u32::MAX);

    let mut items: Vec<ProxyConnectionItem> = entries
        .iter()
        .map(|conn| {
            let target = if conn.metadata.host.is_empty() {
                conn.metadata.destination_ip.as_str()
            } else {
                conn.metadata.host.as_str()
            };
            let host = if conn.metadata.destination_port.is_empty() || target.is_empty() {
                target.to_owned()
            } else {
                format!("{target}:{}", conn.metadata.destination_port)
            };
            let rule = if conn.rule_payload.is_empty() {
                conn.rule.clone()
            } else {
                format!("{}({})", conn.rule, conn.rule_payload)
            };
            ProxyConnectionItem {
                id: conn.id.clone(),
                host,
                network: conn.metadata.network.clone(),
                rule,
                chains: conn.chains.clone(),
                upload: conn.upload,
                download: conn.download,
                start: conn.start.clone(),
            }
        })
        .filter(|item| {
            let Some(ref q) = needle else {
                return true;
            };
            item.host.to_ascii_lowercase().contains(q)
                || item.rule.to_ascii_lowercase().contains(q)
                || item
                    .chains
                    .iter()
                    .any(|c| c.to_ascii_lowercase().contains(q))
        })
        .collect();

    items.sort_by(|a, b| {
        b.upload
            .saturating_add(b.download)
            .cmp(&a.upload.saturating_add(a.download))
            .then_with(|| b.start.cmp(&a.start))
    });
    items.truncate(limit);

    ListConnectionsResponse {
        upload_total: raw.upload_total,
        download_total: raw.download_total,
        total_count,
        connections: items,
    }
}

/// Percent-encodes a proxy or group name according to RFC 3986 unreserved characters
/// for safe embedding in a single URL path segment.
pub(super) fn percent_encode_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw_group(name: &str, group_type: &str, all: &[&str]) -> RawProxyEntry {
        RawProxyEntry {
            name: name.to_owned(),
            proxy_type: group_type.to_owned(),
            now: all.first().map(|s| (*s).to_owned()),
            all: all.iter().map(|s| (*s).to_owned()).collect(),
            alive: true,
            history: Vec::new(),
        }
    }

    #[test]
    fn build_group_views_orders_by_yaml_then_alphabetical_and_supports_global() {
        let mut proxies = HashMap::new();
        proxies.insert(
            "Node-A".to_owned(),
            RawProxyEntry {
                name: "Node-A".to_owned(),
                proxy_type: "Shadowsocks".to_owned(),
                now: None,
                all: Vec::new(),
                alive: true,
                history: vec![DelayHistoryItem { delay: 42 }],
            },
        );
        for (name, kind) in [
            ("GLOBAL", "Selector"),
            ("Zeta", "Selector"),
            ("Alpha", "URLTest"),
            ("Unlisted-B", "Selector"),
            ("Unlisted-A", "Fallback"),
        ] {
            proxies.insert(name.to_owned(), raw_group(name, kind, &["Node-A"]));
        }

        let order = vec!["Zeta".to_owned(), "Alpha".to_owned(), "Zeta".to_owned()];
        let rule_views = build_group_views(&proxies, &order, false);
        let rule_names: Vec<&str> = rule_views.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(
            rule_names,
            vec!["Zeta", "Alpha", "Unlisted-A", "Unlisted-B"]
        );
        assert!(rule_views[0].selectable);
        assert!(!rule_views[1].selectable);
        assert_eq!(rule_views[0].nodes[0].delay_ms, Some(42));

        let global_views = build_group_views(&proxies, &order, true);
        let global_names: Vec<&str> = global_views.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(
            global_names,
            vec!["GLOBAL", "Zeta", "Alpha", "Unlisted-A", "Unlisted-B"]
        );
        assert!(global_views[0].selectable);
    }
}
