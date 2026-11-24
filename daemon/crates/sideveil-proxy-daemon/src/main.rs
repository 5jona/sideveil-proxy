//! SideVeil Proxy privileged control daemon (`uid 0`).
//! Supervises `mihomo`, manages Android 16+ TUN routing with atomic rollback,
//! and bridges JSON-RPC 2.0 calls over SideVeil Hub's `hub.sock`.

mod controller;
mod diagnostics;
mod fetcher;
mod hub_client;
mod mihomo_api;
mod mihomo_proc;
mod routing;
mod smart_toggle;

use std::path::PathBuf;
use std::sync::Arc;

use proxy_core::PLUGIN_ID;
use sideveil_plugin_sdk::CancellationToken;

use crate::controller::ProxyController;
use crate::hub_client::run_hub_loop;
use crate::routing::rollback_tun_routing;

const DEFAULT_HUB_SOCKET: &str = "/data/system/sideveil/run/hub.sock";
const DEFAULT_DATA_DIR: &str = "/data/system/sideveil/data/sideveil.proxy";
const DEFAULT_MIHOMO_BIN: &str = "/data/adb/modules/sideveil_proxy/bin/mihomo";

#[derive(Debug)]
struct DaemonArgs {
    hub_socket: PathBuf,
    data_dir: PathBuf,
    mihomo_bin: PathBuf,
    rollback_only: bool,
}

impl DaemonArgs {
    fn parse() -> Self {
        let mut hub_socket = PathBuf::from(DEFAULT_HUB_SOCKET);
        let mut data_dir = PathBuf::from(DEFAULT_DATA_DIR);
        let mut mihomo_bin = PathBuf::from(DEFAULT_MIHOMO_BIN);
        let mut rollback_only = false;

        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--hub-socket" => {
                    if let Some(v) = args.next() {
                        hub_socket = PathBuf::from(v);
                    }
                }
                "--data-dir" => {
                    if let Some(v) = args.next() {
                        data_dir = PathBuf::from(v);
                    }
                }
                "--mihomo-bin" => {
                    if let Some(v) = args.next() {
                        mihomo_bin = PathBuf::from(v);
                    }
                }
                "--rollback-only" => rollback_only = true,
                _ => {}
            }
        }

        Self {
            hub_socket,
            data_dir,
            mihomo_bin,
            rollback_only,
        }
    }
}

#[tokio::main]
async fn main() {
    let args = DaemonArgs::parse();
    if args.rollback_only {
        rollback_tun_routing().await;
        eprintln!("[{PLUGIN_ID}] network routing rollback completed");
        return;
    }

    if let Err(err) = std::fs::create_dir_all(&args.data_dir) {
        eprintln!(
            "[{PLUGIN_ID}] failed to create data dir {}: {err}",
            args.data_dir.display()
        );
    }

    let controller = Arc::new(ProxyController::new(args.data_dir, args.mihomo_bin));
    controller.startup_restore().await;

    let cancel = CancellationToken::new();
    let refresh_handle =
        tokio::spawn(Arc::clone(&controller).run_auto_refresh_loop(cancel.clone()));
    let hub_ctrl = Arc::clone(&controller);
    let hub_socket = args.hub_socket;
    let hub_cancel = cancel.clone();
    let hub_handle = tokio::spawn(async move {
        run_hub_loop(&hub_socket, hub_ctrl, hub_cancel).await;
    });

    wait_for_shutdown_signal().await;
    eprintln!("[{PLUGIN_ID}] shutdown signal received, rolling back network and stopping mihomo");
    cancel.cancel();
    controller.shutdown().await;
    let _ = hub_handle.await;
    let _ = refresh_handle.await;
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        let mut sigint = signal(SignalKind::interrupt()).ok();
        tokio::select! {
            () = async {
                if let Some(ref mut s) = sigterm {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
            () = async {
                if let Some(ref mut s) = sigint {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
