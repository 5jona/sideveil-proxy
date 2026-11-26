# SideVeil Proxy Rust Daemon Guidelines

Applies to `daemon/`.

- **Module Layout & Size**: Never use `mod.rs` (prefer `foo.rs` + sibling `foo/bar.rs`). Keep source files `<= 300` lines (hard limit `400`).
- **Dual Control-Plane IPC**:
  - Run the SideVeil `hub.sock` lifecycle over `sideveil-plugin-sdk` (`PluginBackendConfig`, `PluginBackendRunner`, `PluginRpcHandler`, `CancellationToken`) instead of hand-rolling UDS framing or reconnect loops.
  - Serve KernelSU WebUI requests over `local_rpc.rs` (`/data/adb/sideveil/run/sideveil-proxy.sock`, `0700` dir / `0600` socket) with kernel `SO_PEERCRED` verification (`uid == 0`) and the built-in CLI client (`sideveil-proxy-daemon rpc <method> --params-b64 <b64>`).
- **Safety & Reliability**: Document every `unsafe` block with `// SAFETY:`. Enforce the workspace Clippy iron cage (`daemon/clippy.toml`, `unwrap_used`, `expect_used`, `await_holding_lock`, `redundant_clone`, `undocumented_unsafe_blocks`). Never hold `std::sync::Mutex` across `.await`; model multi-state lifecycles with `enum`; default new binary-crate internals to private or `pub(crate)`.
- **Pure-TUN Routing, Network Switch & Fail-Safe Rollback**:
  - Operate strictly in pure-TUN mode (`sideveil-tun0`, table 2024, fwmark `0x0040_0000`, `pref 9000` full dual-stack IPv4+IPv6). If TUN activation or the 3s canary probe fails, roll back routing immediately and stop Mihomo so device networking is never stranded. Follow the Android 16 GKI 6.12 kernel and Mihomo constraints in `docs/ARCHITECTURE.md` §3 & §5 (`xt_addrtype` best-effort only, full-label DNS wildcards).
  - On physical `NetworkContextSnapshot` transitions (`on_network_context_changed`), flush stale Mihomo connections minimally via `close_all_connections()` without toggling proxy enablement.
  - Persist configuration and subscription state atomically (`temp -> fsync -> rename`), silently ignoring legacy removed fields on load and dropping them on re-save.
- **Diagnostics, Connectivity & Core Updater**:
  - Keep `connectivity.rs` (8-site concurrent reachability matrix + direct/proxy egress IP lookup) bounded with explicit per-probe timeouts.
  - Keep `updater.rs` + `controller/core_update.rs` atomic: stage under `<data_dir>/bin/`, verify ELF header + optional SHA-256 + `mihomo -v`, preserve `mihomo.bak`, and automatically roll back to backup if hot-restart fails.
- **Privacy**: Never log or persist real subscription URLs, credentials, or personal paths in tests or fixtures.
- **Verification**: Run `mise run daemon:check` (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`).
