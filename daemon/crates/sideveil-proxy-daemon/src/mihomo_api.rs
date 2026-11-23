//! Async HTTP REST client for the local Mihomo External Controller API.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::time::Duration;

use proxy_core::types::{ProxyGroupView, ProxyMode, ProxyNodeView};
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MihomoApiError {
    #[error("http request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("mihomo api returned status {status}: {body}")]
    Status { status: u16, body: String },
    #[error("failed to parse mihomo response: {0}")]
    Parse(String),
}

#[derive(Debug, Clone)]
pub struct MihomoApiClient {
    base_url: String,
    secret: String,
    client: Client,
}

#[derive(Debug, Deserialize)]
struct VersionResp {
    version: String,
}

#[derive(Debug, Deserialize)]
struct ProxiesResp {
    proxies: HashMap<String, RawProxyEntry>,
}

#[derive(Debug, Deserialize)]
struct RawProxyEntry {
    name: String,
    #[serde(rename = "type")]
    proxy_type: String,
    #[serde(default)]
    now: Option<String>,
    #[serde(default)]
    all: Vec<String>,
    #[serde(default)]
    alive: bool,
    #[serde(default)]
    history: Vec<DelayHistoryItem>,
}

#[derive(Debug, Deserialize)]
struct DelayHistoryItem {
    delay: u32,
}

#[derive(Debug, Deserialize)]
struct DelayResp {
    delay: u32,
}

impl MihomoApiClient {
    pub fn new(controller_addr: &str, secret: String) -> Result<Self, MihomoApiError> {
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            base_url: format!("http://{controller_addr}"),
            secret,
            client,
        })
    }

    pub async fn get_version(&self) -> Result<String, MihomoApiError> {
        let resp = self
            .client
            .get(format!("{}/version", self.base_url))
            .bearer_auth(&self.secret)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(MihomoApiError::Status {
                status: status.as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }
        let parsed: VersionResp = resp.json().await?;
        Ok(parsed.version)
    }

    pub async fn set_mode(&self, mode: ProxyMode) -> Result<(), MihomoApiError> {
        let resp = self
            .client
            .patch(format!("{}/configs", self.base_url))
            .bearer_auth(&self.secret)
            .json(&json!({ "mode": mode.as_mihomo_str() }))
            .send()
            .await?;
        check_empty_ok(resp).await
    }

    pub async fn reload_config(&self, path: &str) -> Result<(), MihomoApiError> {
        let resp = self
            .client
            .put(format!("{}/configs?force=true", self.base_url))
            .bearer_auth(&self.secret)
            .json(&json!({ "path": path }))
            .send()
            .await?;
        check_empty_ok(resp).await
    }

    pub async fn list_groups(
        &self,
        group_order: &[String],
    ) -> Result<Vec<ProxyGroupView>, MihomoApiError> {
        let resp = self
            .client
            .get(format!("{}/proxies", self.base_url))
            .bearer_auth(&self.secret)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(MihomoApiError::Status {
                status: status.as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }
        let parsed: ProxiesResp = resp.json().await?;
        Ok(build_group_views(&parsed.proxies, group_order))
    }

    pub async fn select_node(&self, group: &str, node: &str) -> Result<(), MihomoApiError> {
        let encoded_group = percent_encode_segment(group);
        let resp = self
            .client
            .put(format!("{}/proxies/{encoded_group}", self.base_url))
            .bearer_auth(&self.secret)
            .json(&json!({ "name": node }))
            .send()
            .await?;
        check_empty_ok(resp).await
    }

    pub async fn test_node_delay(
        &self,
        node: &str,
        test_url: &str,
        timeout_ms: u32,
    ) -> Result<Option<u32>, MihomoApiError> {
        let encoded_node = percent_encode_segment(node);
        let resp = self
            .client
            .get(format!("{}/proxies/{encoded_node}/delay", self.base_url))
            .bearer_auth(&self.secret)
            .query(&[("url", test_url), ("timeout", &timeout_ms.to_string())])
            .timeout(Duration::from_millis(u64::from(timeout_ms) + 2000))
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(MihomoApiError::Status {
                status: status.as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }
        let parsed: DelayResp = resp.json().await?;
        Ok((parsed.delay > 0).then_some(parsed.delay))
    }

    pub async fn test_group_delay(
        &self,
        group: &str,
        test_url: &str,
        timeout_ms: u32,
    ) -> Result<BTreeMap<String, Option<u32>>, MihomoApiError> {
        let encoded_group = percent_encode_segment(group);
        let resp = self
            .client
            .get(format!("{}/group/{encoded_group}/delay", self.base_url))
            .bearer_auth(&self.secret)
            .query(&[("url", test_url), ("timeout", &timeout_ms.to_string())])
            .timeout(Duration::from_millis(u64::from(timeout_ms) + 8000))
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(MihomoApiError::Status {
                status: status.as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }
        let raw: HashMap<String, u32> = resp
            .json()
            .await
            .map_err(|e| MihomoApiError::Parse(e.to_string()))?;
        let mut out = BTreeMap::new();
        for (name, delay) in raw {
            out.insert(name, if delay > 0 { Some(delay) } else { None });
        }
        Ok(out)
    }
}

async fn check_empty_ok(resp: reqwest::Response) -> Result<(), MihomoApiError> {
    let status = resp.status();
    if status.is_success() {
        return Ok(());
    }
    Err(MihomoApiError::Status {
        status: status.as_u16(),
        body: resp.text().await.unwrap_or_default(),
    })
}

fn build_group_views(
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

fn percent_encode_segment(input: &str) -> String {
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
