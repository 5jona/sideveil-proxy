//! Subscription metadata update, active profile selection, and deletion handlers.

use std::sync::Arc;

use proxy_core::PLUGIN_ID;
use proxy_core::rpc::{
    SubscriptionIdParams, SubscriptionRefreshResponse, UpdateSubscriptionParams,
};
use proxy_core::subscription::validate_subscription_url;
use serde_json::Value;

use super::super::error::{ControllerError, ControllerResult};
use super::super::{ProxyController, parse_params, to_value};

impl ProxyController {
    /// Handles `proxy.updateSubscription` by renaming or updating the remote URL of an existing subscription.
    pub(in crate::controller) async fn rpc_update_subscription(
        &self,
        params: Value,
    ) -> ControllerResult<Value> {
        let p: UpdateSubscriptionParams = parse_params(params)?;
        let new_name = match p.name {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(ControllerError::InvalidParams(
                        "subscription name cannot be empty".to_owned(),
                    ));
                }
                Some(trimmed.to_owned())
            }
            None => None,
        };
        let new_url = match p.url {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(ControllerError::InvalidParams(
                        "subscription URL cannot be empty".to_owned(),
                    ));
                }
                validate_subscription_url(trimmed)?;
                Some(trimmed.to_owned())
            }
            None => None,
        };
        if new_name.is_none() && new_url.is_none() {
            return Err(ControllerError::InvalidParams(
                "at least one of name or url must be provided".to_owned(),
            ));
        }

        let (summary, s) = {
            let mut g = self.inner.lock().await;
            let sub = g
                .state
                .subscriptions
                .iter_mut()
                .find(|s| s.id == p.id)
                .ok_or(ControllerError::SubscriptionNotFound)?;
            if let Some(name) = new_name {
                sub.name = name;
            }
            if let Some(url) = new_url {
                sub.url = Some(url);
                sub.last_error = None;
            }
            (sub.to_summary(), g.state.clone())
        };
        self.persist_state(s).await?;
        Ok(to_value(&SubscriptionRefreshResponse {
            subscription: summary,
        }))
    }

    /// Handles `subscription.select` by switching the active subscription and hot-reloading Mihomo.
    pub(in crate::controller) async fn rpc_select_subscription(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let p: SubscriptionIdParams = parse_params(params)?;
        let life = self.lifecycle_lock.lock().await;
        let (s, was_running) = {
            let mut g = self.inner.lock().await;
            if !g.state.subscriptions.iter().any(|s| s.id == p.id) {
                return Err(ControllerError::SubscriptionNotFound);
            }
            if g.state.active_subscription_id.as_deref() != Some(p.id.as_str()) {
                g.state.selected_nodes.clear();
            }
            g.state.active_subscription_id = Some(p.id);
            (g.state.clone(), g.proc.is_some())
        };
        self.persist_state(s).await?;
        if was_running {
            self.reload_active_config_locked(&life).await?;
        }
        let status = self.get_status().await;
        drop(life);
        self.emit_status(&status);
        if !was_running {
            self.emit_current_groups().await;
        }
        Ok(to_value(&status))
    }

    /// Handles `subscription.delete` by removing the subscription, promoting the next available
    /// profile (or stopping the core when none remain), and broadcasting updated state.
    pub(in crate::controller) async fn rpc_delete_subscription(
        self: &Arc<Self>,
        params: Value,
    ) -> ControllerResult<Value> {
        let p: SubscriptionIdParams = parse_params(params)?;
        let life = self.lifecycle_lock.lock().await;
        let (resp, deleted_active, was_running, has_next_active, s) = {
            let mut g = self.inner.lock().await;
            let deleted_active = g.state.active_subscription_id.as_deref() == Some(p.id.as_str());
            let was_running = g.proc.is_some();
            g.state.subscriptions.retain(|s| s.id != p.id);
            if deleted_active {
                g.state.selected_nodes.clear();
                g.state.active_subscription_id =
                    g.state.subscriptions.first().map(|s| s.id.clone());
                if g.state.active_subscription_id.is_none() {
                    g.state.enabled = false;
                }
            }
            let has_next_active = g.state.active_subscription_id.is_some();
            (
                g.subscription_list_response(),
                deleted_active,
                was_running,
                has_next_active,
                g.state.clone(),
            )
        };
        self.remove_sub_yaml_logged(p.id).await;
        self.persist_state(s).await?;

        let mut reload_emitted_groups = false;
        if deleted_active && was_running {
            if has_next_active {
                match self.reload_active_config_locked(&life).await {
                    Ok(()) => reload_emitted_groups = true,
                    Err(err) => {
                        eprintln!("[{PLUGIN_ID}] failed to reload next active subscription: {err}");
                        self.stop_core_locked(&life).await;
                        let msg = err.to_string();
                        let fb = self
                            .mutate_state(|g| {
                                g.state.enabled = false;
                                g.last_error = Some(msg);
                            })
                            .await;
                        self.persist_state_logged(fb, "deleteSubscription reload fallback")
                            .await;
                    }
                }
            } else {
                self.stop_core_locked(&life).await;
            }
        }
        if deleted_active {
            let status = self.get_status().await;
            drop(life);
            self.emit_status(&status);
        } else {
            drop(life);
        }
        if !reload_emitted_groups {
            self.emit_current_groups().await;
        }
        Ok(to_value(&resp))
    }
}
