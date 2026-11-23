//! Subscription CRUD, refresh, and scheduled auto-update handlers for `ProxyController`.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use proxy_core::PLUGIN_ID;
use proxy_core::rpc::{
    SubscriptionIdParams, SubscriptionImportParams, SubscriptionImportResponse,
    SubscriptionListResponse, SubscriptionRefreshResponse,
};
use proxy_core::state::{
    StoredSubscription, due_for_auto_refresh, generate_subscription_id, remove_subscription_yaml,
    save_state, save_subscription_yaml,
};
use proxy_core::subscription::parse_clash_yaml;
use proxy_core::types::SubscriptionSummary;
use serde_json::Value;

use super::{ERR_INTERNAL, ERR_INVALID_PARAMS, ProxyController, now_ms, parse_params, to_value};
use crate::fetcher::fetch_subscription;

impl ProxyController {
    pub(super) async fn refresh_due_subscriptions(self: &Arc<Self>) {
        let now = now_ms();
        let due_ids: Vec<String> = {
            let guard = self.inner.lock().await;
            let hours = guard.state.auto_update_hours;
            guard
                .state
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

    pub(super) async fn rpc_list_subscriptions(&self) -> Value {
        let guard = self.inner.lock().await;
        let resp = SubscriptionListResponse {
            subscriptions: guard
                .state
                .subscriptions
                .iter()
                .map(StoredSubscription::to_summary)
                .collect(),
            active_id: guard.state.active_subscription_id.clone(),
        };
        to_value(&resp)
    }

    pub(super) async fn rpc_import_subscription(
        self: &Arc<Self>,
        params: Value,
    ) -> Result<Value, (i32, String)> {
        let p: SubscriptionImportParams = parse_params(params)?;
        let trimmed_name = p.name.trim();
        if trimmed_name.is_empty() {
            return Err((
                ERR_INVALID_PARAMS,
                "subscription name is required".to_owned(),
            ));
        }

        let (raw_yaml, user_info, stored_url) =
            if let Some(url) = p.url.filter(|u| !u.trim().is_empty()) {
                let fetched = fetch_subscription(url.trim())
                    .await
                    .map_err(|e| (ERR_INTERNAL, e.to_string()))?;
                (
                    fetched.raw_yaml,
                    fetched.user_info,
                    Some(url.trim().to_owned()),
                )
            } else if let Some(yaml) = p.raw_yaml.filter(|y| !y.trim().is_empty()) {
                (yaml, None, None)
            } else {
                return Err((
                    ERR_INVALID_PARAMS,
                    "either url or rawYaml must be provided".to_owned(),
                ));
            };

        let parsed =
            parse_clash_yaml(&raw_yaml).map_err(|e| (ERR_INVALID_PARAMS, e.to_string()))?;
        let now = now_ms();
        let sub_id = generate_subscription_id(now, self.seq.fetch_add(1, Ordering::Relaxed));
        save_subscription_yaml(&self.data_dir, &sub_id, &raw_yaml)
            .map_err(|e| (ERR_INTERNAL, e.to_string()))?;

        let entry = StoredSubscription {
            id: sub_id.clone(),
            name: trimmed_name.to_owned(),
            url: stored_url,
            node_count: parsed.node_count,
            group_count: parsed.group_count,
            updated_at_ms: now,
            user_info,
            last_error: None,
        };
        let summary = entry.to_summary();

        let active_id = {
            let mut guard = self.inner.lock().await;
            guard.state.subscriptions.push(entry);
            if guard.state.active_subscription_id.is_none() {
                guard.state.active_subscription_id = Some(sub_id);
            }
            save_state(&self.data_dir, &guard.state).map_err(|e| (ERR_INTERNAL, e.to_string()))?;
            guard.state.active_subscription_id.clone()
        };

        self.emit_current_groups().await;

        Ok(to_value(&SubscriptionImportResponse {
            subscription: summary,
            active_id,
        }))
    }

    pub(super) async fn rpc_refresh_subscription(
        self: &Arc<Self>,
        params: Value,
    ) -> Result<Value, (i32, String)> {
        let p: SubscriptionIdParams = parse_params(params)?;
        let summary = self
            .refresh_subscription(&p.id)
            .await
            .map_err(|e| (ERR_INTERNAL, e))?;
        Ok(to_value(&SubscriptionRefreshResponse {
            subscription: summary,
        }))
    }

    pub(super) async fn refresh_subscription(
        self: &Arc<Self>,
        id: &str,
    ) -> Result<SubscriptionSummary, String> {
        let url = {
            let guard = self.inner.lock().await;
            let sub = guard
                .state
                .subscriptions
                .iter()
                .find(|s| s.id == id)
                .ok_or_else(|| "subscription not found".to_owned())?;
            sub.url
                .clone()
                .ok_or_else(|| "local YAML subscription has no remote URL".to_owned())?
        };

        let fetched = match fetch_subscription(&url).await {
            Ok(f) => f,
            Err(err) => {
                let mut guard = self.inner.lock().await;
                if let Some(sub) = guard.state.subscriptions.iter_mut().find(|s| s.id == id) {
                    sub.last_error = Some(err.to_string());
                    self.persist_state_logged(&guard.state, "refreshSubscription error");
                }
                return Err(err.to_string());
            }
        };

        let parsed = parse_clash_yaml(&fetched.raw_yaml).map_err(|e| e.to_string())?;
        save_subscription_yaml(&self.data_dir, id, &fetched.raw_yaml).map_err(|e| e.to_string())?;

        let (summary, is_active, running) = {
            let mut guard = self.inner.lock().await;
            let is_active = guard.state.active_subscription_id.as_deref() == Some(id);
            let running = guard.proc.is_some();
            let sub = guard
                .state
                .subscriptions
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or_else(|| "subscription removed during refresh".to_owned())?;
            sub.node_count = parsed.node_count;
            sub.group_count = parsed.group_count;
            sub.updated_at_ms = now_ms();
            sub.user_info = fetched.user_info;
            sub.last_error = None;
            let summary = sub.to_summary();
            save_state(&self.data_dir, &guard.state).map_err(|e| e.to_string())?;
            (summary, is_active, running)
        };

        if is_active && running {
            let life = self.lifecycle_lock.lock().await;
            let still_active_running = {
                let guard = self.inner.lock().await;
                guard.state.active_subscription_id.as_deref() == Some(id) && guard.proc.is_some()
            };
            if still_active_running && let Err(err) = self.reload_active_config_locked(&life).await
            {
                eprintln!("[{PLUGIN_ID}] failed to reload config after refreshing {id}: {err}");
                return Err(err);
            }
        } else if is_active {
            self.emit_current_groups().await;
        }
        Ok(summary)
    }

    pub(super) async fn rpc_select_subscription(
        self: &Arc<Self>,
        params: Value,
    ) -> Result<Value, (i32, String)> {
        let p: SubscriptionIdParams = parse_params(params)?;
        let life = self.lifecycle_lock.lock().await;
        let was_running = {
            let mut guard = self.inner.lock().await;
            if !guard.state.subscriptions.iter().any(|s| s.id == p.id) {
                return Err((ERR_INVALID_PARAMS, "subscription not found".to_owned()));
            }
            if guard.state.active_subscription_id.as_deref() != Some(p.id.as_str()) {
                guard.state.selected_nodes.clear();
            }
            guard.state.active_subscription_id = Some(p.id);
            save_state(&self.data_dir, &guard.state).map_err(|e| (ERR_INTERNAL, e.to_string()))?;
            guard.proc.is_some()
        };
        if was_running {
            self.reload_active_config_locked(&life)
                .await
                .map_err(|e| (ERR_INTERNAL, e))?;
        }
        let status = self.get_status().await;
        drop(life);
        self.emit_status(&status);
        if !was_running {
            self.emit_current_groups().await;
        }
        Ok(to_value(&status))
    }

    pub(super) async fn rpc_delete_subscription(
        self: &Arc<Self>,
        params: Value,
    ) -> Result<Value, (i32, String)> {
        let p: SubscriptionIdParams = parse_params(params)?;
        let life = self.lifecycle_lock.lock().await;
        let (resp, deleted_active, was_running, has_next_active) = {
            let mut guard = self.inner.lock().await;
            let deleted_active =
                guard.state.active_subscription_id.as_deref() == Some(p.id.as_str());
            let was_running = guard.proc.is_some();
            guard.state.subscriptions.retain(|s| s.id != p.id);
            if deleted_active {
                guard.state.selected_nodes.clear();
                guard.state.active_subscription_id =
                    guard.state.subscriptions.first().map(|s| s.id.clone());
                if guard.state.active_subscription_id.is_none() {
                    guard.state.enabled = false;
                }
            }
            if let Err(err) = remove_subscription_yaml(&self.data_dir, &p.id) {
                eprintln!(
                    "[{PLUGIN_ID}] failed to remove YAML for subscription {}: {err}",
                    p.id
                );
            }
            save_state(&self.data_dir, &guard.state).map_err(|e| (ERR_INTERNAL, e.to_string()))?;
            let has_next_active = guard.state.active_subscription_id.is_some();
            let resp = SubscriptionListResponse {
                subscriptions: guard
                    .state
                    .subscriptions
                    .iter()
                    .map(StoredSubscription::to_summary)
                    .collect(),
                active_id: guard.state.active_subscription_id.clone(),
            };
            (resp, deleted_active, was_running, has_next_active)
        };

        let mut reload_emitted_groups = false;
        if deleted_active && was_running {
            if has_next_active {
                match self.reload_active_config_locked(&life).await {
                    Ok(()) => reload_emitted_groups = true,
                    Err(err) => {
                        eprintln!(
                            "[{PLUGIN_ID}] failed to reload next active subscription after delete: {err}"
                        );
                        self.stop_core_locked(&life).await;
                        let mut guard = self.inner.lock().await;
                        guard.state.enabled = false;
                        guard.last_error = Some(err);
                        self.persist_state_logged(
                            &guard.state,
                            "deleteSubscription reload fallback",
                        );
                    }
                }
            } else {
                self.stop_core_locked(&life).await;
            }
        }
        let status_to_emit = if deleted_active {
            Some(self.get_status().await)
        } else {
            None
        };
        drop(life);

        if let Some(status) = status_to_emit {
            self.emit_status(&status);
        }
        if !reload_emitted_groups {
            self.emit_current_groups().await;
        }
        Ok(to_value(&resp))
    }
}
