//! SideVeil Proxy privileged control daemon (`uid 0`) and CLI RPC client.
//! Supervises `mihomo`, manages Android 16+ TUN routing with atomic rollback,
//! serves a privileged local control UDS for KernelSU WebUI, and bridges JSON-RPC 2.0
//! calls over SideVeil Hub's `hub.sock`.

mod connectivity;
mod controller;
mod diagnostics;
mod fetcher;
mod hub_client;
mod local_rpc;
mod mihomo_api;
mod mihomo_proc;
mod routing;
mod updater;

use std::io::Read as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use proxy_core::PLUGIN_ID;
use serde_json::Value;
use sideveil_plugin_sdk::CancellationToken;

use crate::controller::ProxyController;
use crate::hub_client::run_hub_loop;
use crate::local_rpc::{
    DEFAULT_CONTROL_SOCKET, decode_base64_json, run_cli_rpc, run_control_socket_loop,
};
use crate::routing::rollback_tun_routing;

const DEFAULT_HUB_SOCKET: &str = "/data/system/sideveil/run/hub.sock";
const DEFAULT_DATA_DIR: &str = "/data/system/sideveil/data/sideveil.proxy";
const DEFAULT_MIHOMO_BIN: &str = "/data/adb/modules/sideveil_proxy/bin/mihomo";

#[derive(Debug)]
enum CliMode {
    Daemon(DaemonArgs),
    Rpc(RpcCliArgs),
}

#[derive(Debug)]
struct DaemonArgs {
    hub_socket: PathBuf,
    control_socket: PathBuf,
    data_dir: PathBuf,
    mihomo_bin: PathBuf,
    rollback_only: bool,
}

#[derive(Debug)]
struct RpcCliArgs {
    control_socket: PathBuf,
    method: String,
    params: Option<Value>,
}

fn parse_cli() -> Result<CliMode, String> {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().map(String::as_str) == Some("rpc") {
        let _ = args.next();
        return parse_rpc_cli(args).map(CliMode::Rpc);
    }

    let mut hub_socket = PathBuf::from(DEFAULT_HUB_SOCKET);
    let mut control_socket = PathBuf::from(DEFAULT_CONTROL_SOCKET);
    let mut data_dir = PathBuf::from(DEFAULT_DATA_DIR);
    let mut mihomo_bin = PathBuf::from(DEFAULT_MIHOMO_BIN);
    let mut rollback_only = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--hub-socket" => {
                if let Some(v) = args.next() {
                    hub_socket = PathBuf::from(v);
                }
            }
            "--control-socket" => {
                if let Some(v) = args.next() {
                    control_socket = PathBuf::from(v);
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

    Ok(CliMode::Daemon(DaemonArgs {
        hub_socket,
        control_socket,
        data_dir,
        mihomo_bin,
        rollback_only,
    }))
}

fn parse_rpc_cli<I: Iterator<Item = String>>(mut args: I) -> Result<RpcCliArgs, String> {
    let method = args
        .next()
        .filter(|s| !s.starts_with("--"))
        .ok_or_else(|| {
            "usage: sideveil-proxy-daemon rpc <method> [--params <json> | --params-b64 <b64> | --stdin] [--control-socket <path>]"
                .to_owned()
        })?;
    let mut control_socket = PathBuf::from(DEFAULT_CONTROL_SOCKET);
    let mut params: Option<Value> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--control-socket" => {
                let v = args
                    .next()
                    .ok_or_else(|| "--control-socket requires a path".to_owned())?;
                control_socket = PathBuf::from(v);
            }
            "--params" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--params requires JSON text".to_owned())?;
                params = Some(
                    serde_json::from_str(&raw)
                        .map_err(|e| format!("invalid JSON in --params: {e}"))?,
                );
            }
            "--params-b64" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--params-b64 requires base64 text".to_owned())?;
                params = Some(decode_base64_json(&raw)?);
            }
            "--stdin" => {
                let mut buf = String::new();
                std::io::stdin()
                    .read_to_string(&mut buf)
                    .map_err(|e| format!("failed to read --stdin: {e}"))?;
                let trimmed = buf.trim();
                if !trimmed.is_empty() {
                    params = Some(
                        serde_json::from_str(trimmed)
                            .map_err(|e| format!("invalid JSON on stdin: {e}"))?,
                    );
                }
            }
            other => return Err(format!("unknown rpc argument: {other}")),
        }
    }

    Ok(RpcCliArgs {
        control_socket,
        method,
        params,
    })
}

#[tokio::main]
async fn main() -> ExitCode {
    let mode = match parse_cli() {
        Ok(m) => m,
        Err(err) => {
            eprintln!("[{PLUGIN_ID}] {err}");
            return ExitCode::FAILURE;
        }
    };

    match mode {
        CliMode::Rpc(rpc_args) => {
            match run_cli_rpc(&rpc_args.control_socket, &rpc_args.method, rpc_args.params).await {
                Ok(json_line) => {
                    println!("{json_line}");
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("[{PLUGIN_ID}] rpc error: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        CliMode::Daemon(args) => {
            run_daemon(args).await;
            ExitCode::SUCCESS
        }
    }
}

async fn run_daemon(args: DaemonArgs) {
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
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ =
                std::fs::set_permissions(&args.data_dir, std::fs::Permissions::from_mode(0o700));
        }
    }

    let controller = Arc::new(ProxyController::new(args.data_dir, args.mihomo_bin));
    controller.startup_restore().await;

    let cancel = CancellationToken::new();
    let refresh_handle =
        tokio::spawn(Arc::clone(&controller).run_auto_refresh_loop(cancel.clone()));
    let control_handle = tokio::spawn({
        let sock = args.control_socket;
        let ctrl = Arc::clone(&controller);
        let tok = cancel.clone();
        async move { run_control_socket_loop(&sock, ctrl, tok).await }
    });
    let hub_handle = tokio::spawn({
        let sock = args.hub_socket;
        let ctrl = Arc::clone(&controller);
        let tok = cancel.clone();
        async move { run_hub_loop(&sock, ctrl, tok).await }
    });

    wait_for_shutdown_signal().await;
    eprintln!("[{PLUGIN_ID}] shutdown signal received, rolling back network and stopping mihomo");
    cancel.cancel();
    controller.shutdown().await;
    let _ = control_handle.await;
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
