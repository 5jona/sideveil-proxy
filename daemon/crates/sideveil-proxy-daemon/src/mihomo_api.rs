//! Async HTTP REST client for the local Mihomo External Controller API.

mod delay;
#[cfg(test)]
mod tests;
mod views;

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use proxy_core::types::{ProxyGroupView, ProxyMode};
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;
use thiserror::Error;

pub use self::views::{RawConnectionsResp, summarize_connections};
use self::views::{RawProxyEntry, build_group_views, percent_encode_segment};

/// Errors returned by the loopback Mihomo External Controller REST client.
#[derive(Debug, Error)]
pub enum MihomoApiError {
    /// Underlying HTTP transport or timeout failure.
    #[error("http request failed: {0}")]
    Http(#[from] reqwest::Error),
    /// Controller endpoint returned a non-2xx HTTP status code.
    #[error("mihomo api returned status {status}: {body}")]
    Status {
        /// HTTP status code returned by Mihomo.
        status: u16,
        /// Response body text captured from the failed request.
        body: String,
    },
    /// Controller response payload could not be decoded into the expected schema.
    #[error("failed to parse mihomo response: {0}")]
    Parse(String),
}

/// Loopback Bearer-authenticated REST client talking to Mihomo's External Controller.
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
struct DelayResp {
    delay: u32,
}

const MAX_DELAY_HTTP_TIMEOUT_MS: u64 = 18_000;

fn delay_http_timeout(timeout_ms: u32, overhead_ms: u64) -> Duration {
    Duration::from_millis(
        u64::from(timeout_ms)
            .saturating_add(overhead_ms)
            .min(MAX_DELAY_HTTP_TIMEOUT_MS),
    )
}

impl MihomoApiClient {
    /// Creates a new loopback REST client bound to `http://<controller_addr>` with Bearer `secret`.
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

    /// Queries `GET /version` to verify controller readiness and retrieve the Mihomo version string.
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

    /// Updates the live ClashMeta routing mode (`rule`, `global`, or `direct`) via `PATCH /configs`.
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

    /// Hot-reloads the Mihomo runtime configuration from `path` via `PUT /configs?force=true`.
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

    /// Fetches the raw `/proxies` table from Mihomo's External Controller.
    async fn fetch_raw_proxies(&self) -> Result<HashMap<String, RawProxyEntry>, MihomoApiError> {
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
        Ok(parsed.proxies)
    }

    /// Fetches live strategy groups and node states from `GET /proxies`, ordered by `group_order`.
    pub async fn list_groups(
        &self,
        group_order: &[String],
        include_global: bool,
    ) -> Result<Vec<ProxyGroupView>, MihomoApiError> {
        let proxies = self.fetch_raw_proxies().await?;
        Ok(build_group_views(&proxies, group_order, include_global))
    }

    /// Closes all active connections via `DELETE /connections` to flush stale routes.
    pub async fn close_all_connections(&self) -> Result<(), MihomoApiError> {
        let resp = self
            .client
            .delete(format!("{}/connections", self.base_url))
            .bearer_auth(&self.secret)
            .send()
            .await?;
        check_empty_ok(resp).await
    }

    /// Fetches active connections and cumulative traffic counters via `GET /connections`.
    pub async fn get_connections(&self) -> Result<RawConnectionsResp, MihomoApiError> {
        let resp = self
            .client
            .get(format!("{}/connections", self.base_url))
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
        resp.json()
            .await
            .map_err(|e| MihomoApiError::Parse(e.to_string()))
    }

    /// Selects `node` inside strategy `group` via `PUT /proxies/{group}`.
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

    /// Probes single-node latency via `GET /proxies/{node}/delay`.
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
            .timeout(delay_http_timeout(timeout_ms, 2_000))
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

    /// Probes latency across all nodes in `group` via `GET /group/{group}/delay`.
    /// Gracefully returns an empty map when Mihomo responds with HTTP 503/504 (entire group timed out).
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
            .timeout(delay_http_timeout(timeout_ms, 3_000))
            .send()
            .await?;
        let status = resp.status();
        if matches!(status.as_u16(), 503 | 504) {
            return Ok(BTreeMap::new());
        }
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
