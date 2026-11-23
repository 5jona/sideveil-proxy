//! Strategy group view builders and URL path-segment encoding for Mihomo REST responses.

use std::collections::HashMap;
use std::fmt::Write as _;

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

/// Converts Mihomo's raw `/proxies` table into sorted [`ProxyGroupView`] records,
/// prioritizing subscription YAML declaration order (`group_order`) before alphabetical fallback.
pub(super) fn build_group_views(
    proxies: &HashMap<String, RawProxyEntry>,
    group_order: &[String],
) -> Vec<ProxyGroupView> {
    let mut order_index: HashMap<&str, usize> = HashMap::with_capacity(group_order.len());
    for (idx, name) in group_order.iter().enumerate() {
        order_index.entry(name.as_str()).or_insert(idx);
    }

    let mut groups: Vec<ProxyGroupView> = proxies
        .values()
        .filter(|entry| !entry.all.is_empty() && entry.name != "GLOBAL")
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
        let rank_a = order_index
            .get(a.name.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        let rank_b = order_index
            .get(b.name.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        rank_a.cmp(&rank_b).then_with(|| a.name.cmp(&b.name))
    });
    groups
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
    fn build_group_views_orders_by_yaml_then_alphabetical() {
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
        let views = build_group_views(&proxies, &order);
        let names: Vec<&str> = views.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, vec!["Zeta", "Alpha", "Unlisted-A", "Unlisted-B"]);
        assert!(views[0].selectable);
        assert!(!views[1].selectable);
        assert!(!views[2].selectable);
        assert!(views[3].selectable);
        assert_eq!(views[0].nodes[0].delay_ms, Some(42));
    }
}
