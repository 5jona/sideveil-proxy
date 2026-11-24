//! Static ClashMeta (Mihomo) strategy group & node extraction for offline preview
//! and subscription-order preservation.

mod protocol;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};

use serde_yaml_ng::{Mapping, Value};

use self::protocol::{canonical_group_type, canonical_protocol, resolve_member_protocol};
use crate::subscription::SubscriptionError;
use crate::types::{ProxyGroupView, ProxyNodeView};

fn ykey(k: &str) -> Value {
    Value::String(k.to_owned())
}

/// Extracts `proxy-groups` names in the exact declaration order from a subscription YAML.
pub fn extract_group_order(raw_yaml: &str) -> Vec<String> {
    let Ok(Value::Mapping(root)) = serde_yaml_ng::from_str::<Value>(raw_yaml) else {
        return Vec::new();
    };
    root.get(ykey("proxy-groups"))
        .and_then(Value::as_sequence)
        .map(|seq| {
            seq.iter()
                .filter_map(|item| {
                    item.as_mapping()
                        .and_then(|map| map.get(ykey("name")))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Parses static [`ProxyGroupView`] entries directly from a local ClashMeta subscription YAML
/// so the WebUI can display groups and nodes before Mihomo is started.
pub fn parse_static_groups(
    raw_yaml: &str,
    saved_selections: &BTreeMap<String, String>,
) -> Result<Vec<ProxyGroupView>, SubscriptionError> {
    parse_static_groups_for_mode(raw_yaml, saved_selections, false)
}

/// Parses static [`ProxyGroupView`] entries from a local ClashMeta subscription YAML,
/// optionally prepending a synthetic `GLOBAL` selector when `include_global` is `true`.
pub fn parse_static_groups_for_mode(
    raw_yaml: &str,
    saved_selections: &BTreeMap<String, String>,
    include_global: bool,
) -> Result<Vec<ProxyGroupView>, SubscriptionError> {
    let parsed: Value = serde_yaml_ng::from_str(raw_yaml)?;
    let Value::Mapping(root) = parsed else {
        return Err(SubscriptionError::TopLevelNotMapping);
    };

    let (proxy_order, protocol_map) = extract_proxy_protocols(&root);
    let raw_groups = root
        .get(ykey("proxy-groups"))
        .and_then(Value::as_sequence)
        .cloned()
        .unwrap_or_default();
    let group_types = extract_group_types(&raw_groups);

    let mut groups: Vec<ProxyGroupView> = raw_groups
        .iter()
        .filter_map(|item| {
            build_static_group(
                item,
                &proxy_order,
                &protocol_map,
                &group_types,
                saved_selections,
            )
        })
        .collect();

    if groups.is_empty() && !proxy_order.is_empty() {
        groups.push(build_fallback_group(
            &proxy_order,
            &protocol_map,
            saved_selections,
        ));
    }

    if include_global && (!groups.is_empty() || !proxy_order.is_empty()) {
        groups.insert(
            0,
            build_static_global_group(
                &groups,
                &proxy_order,
                &protocol_map,
                &group_types,
                saved_selections,
            ),
        );
    }

    Ok(groups)
}

fn build_static_global_group(
    groups: &[ProxyGroupView],
    proxy_order: &[String],
    protocol_map: &HashMap<String, String>,
    group_types: &HashMap<String, String>,
    saved_selections: &BTreeMap<String, String>,
) -> ProxyGroupView {
    let mut members: Vec<String> = groups.iter().map(|g| g.name.clone()).collect();
    for proxy in proxy_order {
        if !members.iter().any(|m| m == proxy) {
            members.push(proxy.clone());
        }
    }
    if !members.iter().any(|m| m == "DIRECT") {
        members.push("DIRECT".to_owned());
    }
    let nodes = members
        .iter()
        .map(|member| ProxyNodeView {
            name: member.clone(),
            protocol: resolve_member_protocol(member, protocol_map, group_types),
            delay_ms: None,
            alive: true,
        })
        .collect();
    let selected = saved_selections
        .get("GLOBAL")
        .filter(|saved| members.iter().any(|m| m == *saved))
        .cloned()
        .or_else(|| members.first().cloned())
        .unwrap_or_default();
    ProxyGroupView {
        name: "GLOBAL".to_owned(),
        group_type: "Selector".to_owned(),
        selected,
        selectable: true,
        nodes,
    }
}

fn extract_proxy_protocols(root: &Mapping) -> (Vec<String>, HashMap<String, String>) {
    let mut proxy_order = Vec::new();
    let mut protocol_map = HashMap::new();
    let Some(seq) = root.get(ykey("proxies")).and_then(Value::as_sequence) else {
        return (proxy_order, protocol_map);
    };
    for item in seq {
        let Some(map) = item.as_mapping() else {
            continue;
        };
        let Some(name) = map
            .get(ykey("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let proto = map
            .get(ykey("type"))
            .and_then(Value::as_str)
            .map_or_else(|| "Unknown".to_owned(), canonical_protocol);
        proxy_order.push(name.to_owned());
        protocol_map.insert(name.to_owned(), proto);
    }
    (proxy_order, protocol_map)
}

fn extract_group_types(raw_groups: &[Value]) -> HashMap<String, String> {
    let mut group_types = HashMap::new();
    for item in raw_groups {
        if let Some(map) = item.as_mapping()
            && let Some(name) = map
                .get(ykey("name"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        {
            let gtype = map
                .get(ykey("type"))
                .and_then(Value::as_str)
                .map_or_else(|| "Selector".to_owned(), canonical_group_type);
            group_types.insert(name.to_owned(), gtype);
        }
    }
    group_types
}

fn build_static_group(
    item: &Value,
    proxy_order: &[String],
    protocol_map: &HashMap<String, String>,
    group_types: &HashMap<String, String>,
    saved_selections: &BTreeMap<String, String>,
) -> Option<ProxyGroupView> {
    let map = item.as_mapping()?;
    let name = map
        .get(ykey("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    if name == "GLOBAL" {
        return None;
    }
    let group_type = group_types
        .get(name)
        .cloned()
        .unwrap_or_else(|| "Selector".to_owned());
    let selectable = group_type == "Selector";
    let members = collect_group_members(map, proxy_order);
    let nodes = members
        .iter()
        .map(|member| ProxyNodeView {
            name: member.clone(),
            protocol: resolve_member_protocol(member, protocol_map, group_types),
            delay_ms: None,
            alive: true,
        })
        .collect();
    let selected = saved_selections
        .get(name)
        .filter(|saved| members.iter().any(|m| m == *saved))
        .cloned()
        .or_else(|| members.first().cloned())
        .unwrap_or_default();
    Some(ProxyGroupView {
        name: name.to_owned(),
        group_type,
        selected,
        selectable,
        nodes,
    })
}

fn build_fallback_group(
    proxy_order: &[String],
    protocol_map: &HashMap<String, String>,
    saved_selections: &BTreeMap<String, String>,
) -> ProxyGroupView {
    let nodes = proxy_order
        .iter()
        .map(|name| ProxyNodeView {
            name: name.clone(),
            protocol: protocol_map
                .get(name)
                .cloned()
                .unwrap_or_else(|| "Unknown".to_owned()),
            delay_ms: None,
            alive: true,
        })
        .collect();
    let selected = saved_selections
        .get("PROXY")
        .filter(|saved| proxy_order.iter().any(|m| m == *saved))
        .cloned()
        .or_else(|| proxy_order.first().cloned())
        .unwrap_or_default();
    ProxyGroupView {
        name: "PROXY".to_owned(),
        group_type: "Selector".to_owned(),
        selected,
        selectable: true,
        nodes,
    }
}

fn collect_group_members(map: &Mapping, all_proxies: &[String]) -> Vec<String> {
    let mut members: Vec<String> = map
        .get(ykey("proxies"))
        .and_then(Value::as_sequence)
        .map(|seq| {
            seq.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let include_all = map
        .get(ykey("include-all"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || map
            .get(ykey("include-all-proxies"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
    if include_all {
        for proxy in all_proxies {
            if !members.iter().any(|m| m == proxy) {
                members.push(proxy.clone());
            }
        }
    }
    members
}
