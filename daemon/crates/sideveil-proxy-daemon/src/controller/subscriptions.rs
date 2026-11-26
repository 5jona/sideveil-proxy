//! Subscription listing, import, refresh, and scheduled auto-update handlers for `ProxyController`.

mod manage;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use proxy_core::PLUGIN_ID;
use proxy_core::rpc::{
    SubscriptionIdParams, SubscriptionImportParams, SubscriptionImportResponse,
    SubscriptionRefreshResponse,
};
use proxy_core::state::{StoredSubscription, due_for_auto_refresh, generate_subscription_id};
use proxy_core::subscription::normalize_subscription_payload;
use proxy_core::types::SubscriptionSummary;
use serde_json::Value;

use super::error::{ControllerError, ControllerResult};
use super::{ProxyController, now_ms, parse_params, to_value};
use crate::fetcher::fetch_subscription;

impl ProxyController {
    /// Refreshes all remote subscriptions that have reached their `auto_update_hours` threshold.
    pub(super) async fn refresh_due_subscriptions(self: &Arc<Self>) {
        let now = now_ms();
        let due_ids: Vec<String> = {
            let g = self.inner.lock().await;
            let hours = g.state.auto_update_hours;
            g.state
                .subscriptions
                .iter()
                .filter(|s| due_for_auto_refresh(s, now, hours))
                .map(|s| s.id.clone())
                .collect()
        };
        for id in due_ids {
            if let Err(err) = self.refresh_subscription(&id).await {
                eprintln!("[{PLUGIN_ID}] auto-refresh failed for subscription {id}: {err}");
            }
        }
    }

    /// Handles `subscription.list` by returning redacted summaries and the active subscription ID.
    pub(super) async fn rpc_list_subscriptions(&self) -> Value {
        to_value(&self.inner.lock().await.subscription_list_response())
    }

    /// Handles `subscription.import` from either a remote HTTP(S) URL or raw ClashMeta YAML text.
    pub(super) async fn rpc_import_subscription(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let p: SubscriptionImportParams = parse_params(params)?;
        let name = p.name.trim();
        if name.is_empty() {
            return Err(ControllerError::InvalidParams(
                "subscription name is required".to_owned(),
            ));
        }

        let is_running = self.inner.lock().await.proc.is_some();
        let (raw_payload, user_info, stored_url) =
            if let Some(u) = p.url.filter(|u| !u.trim().is_empty()) {
                let url = u.trim().to_owned();
                let fetched = fetch_subscription(&url, is_running).await?;
                (fetched.raw_yaml, fetched.user_info, Some(url))
            } else if let Some(yaml) = p.raw_yaml.filter(|y| !y.trim().is_empty()) {
                (yaml, None, None)
            } else {
                return Err(ControllerError::InvalidParams(
                    "either url or rawYaml must be provided".to_owned(),
                ));
            };

        let (normalized_yaml, parsed) = normalize_subscription_payload(&raw_payload)?;
        let now = now_ms();
        let sub_id = generate_subscription_id(now, self.seq.fetch_add(1, Ordering::Relaxed));
        self.save_sub_yaml_async(sub_id.clone(), normalized_yaml)
            .await?;

        let entry = StoredSubscription {
            id: sub_id.clone(),
            name: name.to_owned(),
            url: stored_url,
            node_count: parsed.node_count,
            group_count: parsed.group_count,
            updated_at_ms: now,
            user_info,
            last_error: None,
        };
        let subscription = entry.to_summary();
        let should_activate = p.activate.unwrap_or(true);
        let (s, activated_while_running) = {
            let mut g = self.inner.lock().await;
            let prev_active = g.state.active_subscription_id.clone();
            g.state.subscriptions.push(entry);
            let activate_now = should_activate || g.state.active_subscription_id.is_none();
            if activate_now {
                if prev_active.as_deref() != Some(sub_id.as_str()) {
                    g.state.selected_nodes.clear();
                }
                g.state.active_subscription_id = Some(sub_id.clone());
            }
            (g.state.clone(), activate_now && g.proc.is_some())
        };
        let active_id = s.active_subscription_id.clone();
        self.persist_state(s).await?;
        if activated_while_running {
            let life = self.lifecycle_lock.lock().await;
            if let Err(err) = self.reload_active_config_locked(&life).await {
                eprintln!("[{PLUGIN_ID}] failed to reload config after importing {sub_id}: {err}");
                self.emit_current_groups().await;
            }
        } else {
            self.emit_current_groups().await;
        }

        Ok(to_value(&SubscriptionImportResponse {
            subscription,
            active_id,
        }))
    }

    /// Handles `subscription.refresh` for a single stored remote subscription ID.
    pub(super) async fn rpc_refresh_subscription(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let p: SubscriptionIdParams = parse_params(params)?;
        let subscription = self.refresh_subscription(&p.id).await?;
        Ok(to_value(&SubscriptionRefreshResponse { subscription }))
    }

    /// Fetches, validates, persists, and hot-reloads (if active) a remote subscription by `id`.
    pub(super) async fn refresh_subscription(
        self: &Arc<Self>,
        id: &str,
    ) -> ControllerResult<SubscriptionSummary> {
        let (url, is_running) = {
            let g = self.inner.lock().await;
            (g.remote_sub_url(id)?, g.proc.is_some())
        };

        let fetched = match fetch_subscription(&url, is_running).await {
            Ok(f) => f,
            Err(err) => {
                let msg = err.to_string();
                let s = self
                    .mutate_state(|g| {
                        if let Some(sub) = g.state.subscriptions.iter_mut().find(|s| s.id == id) {
                            sub.last_error = Some(msg);
                        }
                    })
                    .await;
                self.persist_state_logged(s, "refreshSubscription error")
                    .await;
                return Err(ControllerError::SubscriptionFetch(err));
            }
        };

        let (normalized_yaml, parsed) = normalize_subscription_payload(&fetched.raw_yaml)?;
        self.save_sub_yaml_async(id.to_owned(), normalized_yaml)
            .await?;

        let (summary, is_active, running, s) = {
            let mut g = self.inner.lock().await;
            let is_active = g.state.active_subscription_id.as_deref() == Some(id);
            let running = g.proc.is_some();
            let sub = g
                .state
                .subscriptions
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or(ControllerError::SubscriptionRemovedDuringRefresh)?;
            sub.node_count = parsed.node_count;
            sub.group_count = parsed.group_count;
            sub.updated_at_ms = now_ms();
            sub.user_info = fetched.user_info;
            sub.last_error = None;
            (sub.to_summary(), is_active, running, g.state.clone())
        };
        self.persist_state(s).await?;

        if is_active && running {
            let life = self.lifecycle_lock.lock().await;
            let still_active = {
                let g = self.inner.lock().await;
                g.state.active_subscription_id.as_deref() == Some(id) && g.proc.is_some()
            };
            if still_active && let Err(err) = self.reload_active_config_locked(&life).await {
                eprintln!("[{PLUGIN_ID}] failed to reload config after refreshing {id}: {err}");
                return Err(err);
            }
        } else if is_active {
            self.emit_current_groups().await;
        }
        Ok(summary)
    }
}
