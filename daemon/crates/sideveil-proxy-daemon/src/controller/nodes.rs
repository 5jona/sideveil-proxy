//! Node listing, selection, and delay testing RPC handlers for `ProxyController`.

use proxy_core::groups::{extract_group_order, parse_static_groups};
use proxy_core::rpc::{
    NodesListResponse, SelectNodeParams, SelectNodeResponse, TestDelayParams, TestDelayResponse,
    TestGroupDelayParams, TestGroupDelayResponse,
};
use proxy_core::state::{load_subscription_yaml, save_state};
use proxy_core::subscription::validate_subscription_url;
use proxy_core::types::ProxyGroupView;
use proxy_core::{DEFAULT_DELAY_TEST_URL, DEFAULT_DELAY_TIMEOUT_MS};
use serde_json::Value;

use super::{ERR_INTERNAL, ERR_INVALID_PARAMS, ProxyController, now_ms, parse_params, to_value};

const MIN_DELAY_TIMEOUT_MS: u32 = 500;
const MAX_DELAY_TIMEOUT_MS: u32 = 15_000;

fn resolve_delay_probe_args(
    raw_url: Option<&str>,
    raw_timeout_ms: Option<u32>,
) -> Result<(&str, u32), (i32, String)> {
    let url = match raw_url.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => {
            validate_subscription_url(custom)
                .map_err(|e| (ERR_INVALID_PARAMS, format!("invalid delay probe URL: {e}")))?;
            custom
        }
        None => DEFAULT_DELAY_TEST_URL,
    };
    let timeout_ms = raw_timeout_ms
        .unwrap_or(DEFAULT_DELAY_TIMEOUT_MS)
        .clamp(MIN_DELAY_TIMEOUT_MS, MAX_DELAY_TIMEOUT_MS);
    Ok((url, timeout_ms))
}

impl ProxyController {
    pub(super) async fn load_current_groups(&self) -> Result<(Vec<ProxyGroupView>, bool), String> {
        let (api, active_sub_id, selected_nodes) = {
            let guard = self.inner.lock().await;
            (
                guard.api.clone(),
                guard.state.active_subscription_id.clone(),
                guard.state.selected_nodes.clone(),
            )
        };
        let raw_yaml = active_sub_id
            .as_deref()
            .and_then(|id| load_subscription_yaml(&self.data_dir, id).ok());

        if let Some(client) = api {
            let group_order = raw_yaml
                .as_deref()
                .map(extract_group_order)
                .unwrap_or_default();
            let groups = client
                .list_groups(&group_order)
                .await
                .map_err(|e| e.to_string())?;
            return Ok((groups, true));
        }

        if let Some(yaml) = raw_yaml {
            let groups = parse_static_groups(&yaml, &selected_nodes).map_err(|e| e.to_string())?;
            return Ok((groups, false));
        }

        Ok((Vec::new(), false))
    }

    pub(super) async fn emit_current_groups(&self) {
        if let Ok((groups, live)) = self.load_current_groups().await {
            self.emit_groups(groups, live);
        }
    }

    pub(super) async fn rpc_list_nodes(&self) -> Result<Value, (i32, String)> {
        let (groups, live) = self
            .load_current_groups()
            .await
            .map_err(|e| (ERR_INTERNAL, e))?;
        Ok(to_value(&NodesListResponse {
            groups,
            live,
            updated_at_ms: now_ms(),
        }))
    }

    pub(super) async fn rpc_select_node(&self, params: Value) -> Result<Value, (i32, String)> {
        let p: SelectNodeParams = parse_params(params)?;
        let api = {
            let guard = self.inner.lock().await;
            if guard.api.is_none() && guard.state.active_subscription_id.is_none() {
                return Err((ERR_INTERNAL, "no active subscription selected".to_owned()));
            }
            guard.api.clone()
        };
        if let Some(client) = api {
            client
                .select_node(&p.group, &p.node)
                .await
                .map_err(|e| (ERR_INTERNAL, e.to_string()))?;
        }
        {
            let mut guard = self.inner.lock().await;
            if guard.state.active_subscription_id.is_some() {
                guard
                    .state
                    .selected_nodes
                    .insert(p.group.clone(), p.node.clone());
                save_state(&self.data_dir, &guard.state)
                    .map_err(|e| (ERR_INTERNAL, e.to_string()))?;
            }
        }
        Ok(to_value(&SelectNodeResponse {
            group: p.group,
            selected: p.node,
        }))
    }

    pub(super) async fn rpc_test_delay(&self, params: Value) -> Result<Value, (i32, String)> {
        let p: TestDelayParams = parse_params(params)?;
        let (url, timeout_ms) = resolve_delay_probe_args(p.url.as_deref(), p.timeout_ms)?;
        let client = self
            .inner
            .lock()
            .await
            .api
            .clone()
            .ok_or_else(|| (ERR_INTERNAL, "proxy core is not running".to_owned()))?;
        let resp = match client.test_node_delay(&p.node, url, timeout_ms).await {
            Ok(delay_ms) => TestDelayResponse {
                node: p.node,
                delay_ms,
                error: None,
            },
            Err(err) => TestDelayResponse {
                node: p.node,
                delay_ms: None,
                error: Some(err.to_string()),
            },
        };
        Ok(to_value(&resp))
    }

    pub(super) async fn rpc_test_group_delay(&self, params: Value) -> Result<Value, (i32, String)> {
        let p: TestGroupDelayParams = parse_params(params)?;
        let (url, timeout_ms) = resolve_delay_probe_args(p.url.as_deref(), p.timeout_ms)?;
        let client = self
            .inner
            .lock()
            .await
            .api
            .clone()
            .ok_or_else(|| (ERR_INTERNAL, "proxy core is not running".to_owned()))?;
        let delays = client
            .test_group_delay(&p.group, url, timeout_ms)
            .await
            .map_err(|e| (ERR_INTERNAL, e.to_string()))?;
        Ok(to_value(&TestGroupDelayResponse {
            group: p.group,
            delays,
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use proxy_core::rpc::{NodesListResponse, SubscriptionImportResponse, events, methods};
    use proxy_core::state::load_state;
    use serde_json::json;

    use super::*;
    use crate::hub_client::RpcRequest;

    const SUB_A_YAML: &str = r#"
proxies:
  - { name: "Node-A1", type: anytls, server: a1.example.invalid, port: 443 }
  - { name: "Node-A2", type: hysteria2, server: a2.example.invalid, port: 8443 }
proxy-groups:
  - { name: "Zeta-Main", type: select, proxies: ["Node-A1", "Node-A2", DIRECT] }
  - { name: "Alpha-Auto", type: url-test, proxies: ["Node-A1", "Node-A2"] }
"#;

    const SUB_B_YAML: &str = r#"
proxies:
  - { name: "Node-B1", type: vless, server: b1.example.invalid, port: 443 }
proxy-groups:
  - { name: "Beta-Main", type: select, proxies: ["Node-B1", DIRECT] }
"#;

    fn temp_data_dir() -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "sideveil-proxy-daemon-nodes-test-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    fn rpc_req(id: u64, method: &str, params: Option<Value>) -> RpcRequest {
        RpcRequest {
            id: id.to_string(),
            method: method.to_owned(),
            params,
        }
    }

    async fn call_ok(ctrl: &Arc<ProxyController>, method: &str, params: Option<Value>) -> Value {
        ctrl.handle_rpc(rpc_req(1, method, params))
            .await
            .result
            .expect(method)
    }

    async fn import_sub(ctrl: &Arc<ProxyController>, name: &str, yaml: &str) -> String {
        let val = call_ok(
            ctrl,
            methods::SUBSCRIPTION_IMPORT,
            Some(json!({ "name": name, "rawYaml": yaml })),
        )
        .await;
        let resp: SubscriptionImportResponse = serde_json::from_value(val).expect("decode import");
        resp.subscription.id
    }

    #[tokio::test]
    async fn offline_preview_and_selection_persist_without_broadcast() {
        let data_dir = temp_data_dir();
        let ctrl = Arc::new(ProxyController::new(
            data_dir.clone(),
            data_dir.join("missing-mihomo"),
        ));
        let mut rx = ctrl.subscribe_events();

        let empty: NodesListResponse = serde_json::from_value(
            ctrl.handle_rpc(rpc_req(1, methods::NODES_LIST, None))
                .await
                .result
                .expect("empty nodes list"),
        )
        .expect("decode empty");
        assert_eq!(empty.groups, Vec::new());
        assert!(!empty.live);

        let err_resp = ctrl
            .handle_rpc(rpc_req(
                2,
                methods::NODES_SELECT,
                Some(json!({ "group": "Zeta-Main", "node": "Node-A2" })),
            ))
            .await;
        assert!(err_resp.error.is_some());

        let _primary_id = import_sub(&ctrl, "Sub-A", SUB_A_YAML).await;
        let ev = rx.try_recv().expect("groups event after import");
        assert_eq!(ev.event, events::GROUPS_UPDATED);
        let payload: NodesListResponse =
            serde_json::from_value(ev.payload.expect("payload")).expect("decode payload");
        assert!(!payload.live);
        assert_eq!(payload.groups[0].name, "Zeta-Main");
        assert_eq!(payload.groups[1].name, "Alpha-Auto");

        let sel = ctrl
            .handle_rpc(rpc_req(
                3,
                methods::NODES_SELECT,
                Some(json!({ "group": "Zeta-Main", "node": "Node-A2" })),
            ))
            .await
            .result
            .expect("offline select");
        assert_eq!(sel["selected"], "Node-A2");
        assert!(rx.try_recv().is_err());

        let persisted = load_state(&data_dir).expect("load state");
        assert_eq!(
            persisted
                .selected_nodes
                .get("Zeta-Main")
                .map(String::as_str),
            Some("Node-A2")
        );

        let listed: NodesListResponse = serde_json::from_value(
            ctrl.handle_rpc(rpc_req(4, methods::NODES_LIST, None))
                .await
                .result
                .expect("nodes list"),
        )
        .expect("decode list");
        assert!(!listed.live);
        assert_eq!(listed.groups[0].selected, "Node-A2");
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[tokio::test]
    async fn subscription_switch_and_delete_reset_saved_selection() {
        let data_dir = temp_data_dir();
        let ctrl = Arc::new(ProxyController::new(
            data_dir.clone(),
            data_dir.join("missing-mihomo"),
        ));
        let mut rx = ctrl.subscribe_events();

        let primary_id = import_sub(&ctrl, "Sub-A", SUB_A_YAML).await;
        let _ = rx.try_recv();
        call_ok(
            &ctrl,
            methods::NODES_SELECT,
            Some(json!({ "group": "Zeta-Main", "node": "Node-A2" })),
        )
        .await;

        let secondary_id = import_sub(&ctrl, "Sub-B", SUB_B_YAML).await;
        let _ = rx.try_recv();

        call_ok(
            &ctrl,
            methods::SUBSCRIPTION_SELECT,
            Some(json!({ "id": secondary_id })),
        )
        .await;
        assert!(
            load_state(&data_dir)
                .expect("state")
                .selected_nodes
                .is_empty()
        );
        assert_eq!(
            rx.try_recv().expect("status event").event,
            events::STATUS_CHANGED
        );
        let switched = rx.try_recv().expect("groups event");
        assert_eq!(switched.event, events::GROUPS_UPDATED);
        let switched_groups: NodesListResponse =
            serde_json::from_value(switched.payload.expect("payload")).expect("decode");
        assert!(!switched_groups.live);
        assert_eq!(switched_groups.groups[0].name, "Beta-Main");

        call_ok(
            &ctrl,
            methods::NODES_SELECT,
            Some(json!({ "group": "Beta-Main", "node": "DIRECT" })),
        )
        .await;
        call_ok(
            &ctrl,
            methods::SUBSCRIPTION_DELETE,
            Some(json!({ "id": secondary_id })),
        )
        .await;

        let after_del = load_state(&data_dir).expect("state after delete");
        assert_eq!(
            after_del.active_subscription_id.as_deref(),
            Some(primary_id.as_str())
        );
        assert!(after_del.selected_nodes.is_empty());
        assert_eq!(
            rx.try_recv().expect("status event after delete").event,
            events::STATUS_CHANGED
        );
        let ev_del = rx.try_recv().expect("groups event after delete");
        assert_eq!(ev_del.event, events::GROUPS_UPDATED);
        let a_groups: NodesListResponse =
            serde_json::from_value(ev_del.payload.expect("payload")).expect("decode");
        assert_eq!(a_groups.groups[0].name, "Zeta-Main");
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn delay_probe_args_clamp_timeout_and_validate_url() {
        assert_eq!(
            resolve_delay_probe_args(None, Some(10)).expect("min clamp"),
            (DEFAULT_DELAY_TEST_URL, MIN_DELAY_TIMEOUT_MS)
        );
        assert_eq!(
            resolve_delay_probe_args(Some("https://probe.example.invalid/204"), Some(99_000))
                .expect("max clamp"),
            ("https://probe.example.invalid/204", MAX_DELAY_TIMEOUT_MS)
        );
        assert!(resolve_delay_probe_args(Some("file:///etc/passwd"), None).is_err());
    }
}
