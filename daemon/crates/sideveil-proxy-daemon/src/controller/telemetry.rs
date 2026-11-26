//! Live traffic, active connection listing/flushing, and connectivity diagnostics RPC handlers.

use std::sync::Arc;
use std::time::{Duration, Instant};

use proxy_core::config_gen::effective_dns_enhanced_mode;
use proxy_core::rpc::{
    CloseConnectionsResponse, ListConnectionsParams, ListConnectionsResponse, ProxyTrafficResponse,
};
use serde_json::Value;

use super::error::ControllerResult;
use super::slot::CachedConnectionsSnapshot;
use super::{ProxyController, parse_params, to_value};
use crate::connectivity::egress::check_egress_ip;
use crate::connectivity::run_connectivity_test;
use crate::diagnostics::{DiagnosticsContext, run_diagnostics};
use crate::mihomo_api::{MihomoApiClient, RawConnectionsResp, summarize_connections};

const DEFAULT_CONNECTIONS_LIMIT: usize = 100;
const MAX_CONNECTIONS_LIMIT: usize = 200;
const CONNECTIONS_CACHE_TTL: Duration = Duration::from_millis(400);

impl ProxyController {
    async fn get_connections_cached(
        &self,
        client: &MihomoApiClient,
        generation: Option<u64>,
    ) -> ControllerResult<Arc<RawConnectionsResp>> {
        let mut cache = self.connections_cache.lock().await;
        if let Some(entry) = cache.as_ref()
            && entry.generation == generation
            && entry.fetched_at.elapsed() < CONNECTIONS_CACHE_TTL
        {
            return Ok(Arc::clone(&entry.raw));
        }
        let raw = Arc::new(client.get_connections().await?);
        *cache = Some(CachedConnectionsSnapshot {
            generation,
            fetched_at: Instant::now(),
            raw: Arc::clone(&raw),
        });
        Ok(raw)
    }

    /// Handles `proxy.closeConnections` by flushing all active Mihomo connections.
    pub(super) async fn rpc_close_connections(&self) -> ControllerResult<Value> {
        let api = self.inner.lock().await.api.clone();
        let Some(client) = api else {
            return Ok(to_value(&CloseConnectionsResponse { closed: false }));
        };
        client.close_all_connections().await?;
        *self.connections_cache.lock().await = None;
        Ok(to_value(&CloseConnectionsResponse { closed: true }))
    }

    /// Handles `proxy.getTraffic` by computing live throughput and active connection counts
    /// from Mihomo's `GET /connections` counters.
    pub(super) async fn rpc_get_traffic(&self) -> ControllerResult<Value> {
        let (api, generation) = {
            let g = self.inner.lock().await;
            (g.api.clone(), g.proc_generation)
        };
        let Some(client) = api else {
            return Ok(to_value(&ProxyTrafficResponse::default()));
        };
        let raw = self.get_connections_cached(&client, generation).await?;
        let active_connections = raw
            .connections
            .as_ref()
            .and_then(|list| u32::try_from(list.len()).ok())
            .unwrap_or(0);
        let now = Instant::now();

        let (up_bps, down_bps) = {
            let mut g = self.inner.lock().await;
            let rates = match g.last_traffic_sample {
                Some((prev_at, prev_up, prev_down)) => {
                    let elapsed_ms = now.duration_since(prev_at).as_millis() as u64;
                    if elapsed_ms >= 100 {
                        let up_delta = raw.upload_total.saturating_sub(prev_up);
                        let down_delta = raw.download_total.saturating_sub(prev_down);
                        (
                            up_delta.saturating_mul(1000) / elapsed_ms,
                            down_delta.saturating_mul(1000) / elapsed_ms,
                        )
                    } else {
                        (0, 0)
                    }
                }
                None => (0, 0),
            };
            g.last_traffic_sample = Some((now, raw.upload_total, raw.download_total));
            rates
        };

        Ok(to_value(&ProxyTrafficResponse {
            up_bps,
            down_bps,
            up_total: raw.upload_total,
            down_total: raw.download_total,
            active_connections,
        }))
    }

    /// Handles `proxy.listConnections` with optional case-insensitive search and limit cap.
    pub(super) async fn rpc_list_connections(&self, params: Value) -> ControllerResult<Value> {
        let p: ListConnectionsParams = if params.is_null() {
            ListConnectionsParams::default()
        } else {
            parse_params(params)?
        };
        let (api, generation) = {
            let g = self.inner.lock().await;
            (g.api.clone(), g.proc_generation)
        };
        let Some(client) = api else {
            return Ok(to_value(&ListConnectionsResponse::default()));
        };
        let limit = p.limit.map_or(DEFAULT_CONNECTIONS_LIMIT, |v| {
            (v as usize).clamp(1, MAX_CONNECTIONS_LIMIT)
        });
        let raw = self.get_connections_cached(&client, generation).await?;
        let summary = summarize_connections(&raw, p.search.as_deref(), limit);
        Ok(to_value(&summary))
    }

    /// Handles `proxy.runDiagnostics` by running all Android routing, DNS, GeoData, and
    /// Google/FCM connectivity probes concurrently.
    pub(super) async fn rpc_run_diagnostics(&self) -> Value {
        let ctx = {
            let g = self.inner.lock().await;
            DiagnosticsContext {
                mixed_port: g.state.mixed_port,
                running: g.proc.is_some(),
                ipv6_enabled: g.state.advanced.ipv6,
                effective_dns_mode: effective_dns_enhanced_mode(
                    &g.state.advanced,
                    &g.state.app_routing,
                ),
                raw_core_logs: g
                    .proc
                    .as_ref()
                    .map(|p| p.recent_stderr_lines(20))
                    .unwrap_or_default(),
            }
        };
        let report = run_diagnostics(&self.data_dir, ctx).await;
        to_value(&report)
    }

    /// Handles `proxy.testConnectivity` by probing domestic, global, AI, streaming, and FCM targets.
    pub(super) async fn rpc_test_connectivity(&self) -> Value {
        let (mixed_port, running) = {
            let g = self.inner.lock().await;
            (g.state.mixed_port, g.proc.is_some())
        };
        let report = run_connectivity_test(mixed_port, running).await;
        to_value(&report)
    }

    /// Handles `proxy.checkEgressIp` by comparing proxy exit IP against SO_MARK direct exit IP.
    pub(super) async fn rpc_check_egress_ip(&self) -> Value {
        let (mixed_port, running) = {
            let g = self.inner.lock().await;
            (g.state.mixed_port, g.proc.is_some())
        };
        let report = check_egress_ip(mixed_port, running).await;
        to_value(&report)
    }
}
