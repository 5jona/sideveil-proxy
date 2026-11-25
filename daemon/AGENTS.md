# SideVeil Proxy Rust Daemon Guidelines

Applies to `daemon/`.

- **Module Layout & Size**: Never use `mod.rs` (prefer `foo.rs` + sibling `foo/bar.rs`). Keep source files `<= 300` lines (hard limit `400`).
- **Native Plugin SDK**: Run the `hub.sock` lifecycle over `sideveil-plugin-sdk` (`PluginBackendConfig`, `PluginBackendRunner`, `PluginRpcHandler`, `CancellationToken`) instead of hand-rolling UDS framing or reconnect loops.
- **Safety & Reliability**: Document every `unsafe` block with `// SAFETY:`. Enforce the workspace Clippy iron cage (`daemon/clippy.toml`, `unwrap_used`, `expect_used`, `await_holding_lock`, `redundant_clone`, `undocumented_unsafe_blocks`). Never hold `std::sync::Mutex` across `.await`; model multi-state lifecycles with `enum`; default new binary-crate internals to private or `pub(crate)`.
- **IPC, Routing & Fail-Safe Rollback**:
  - Authenticate UDS peers via kernel `SO_PEERCRED` where applicable and respect SideVeil hub protocol contracts.
  - Ensure TUN setup and policy routing (table 2024 / fwmark / `pref 9000` full dual-stack IPv4+IPv6) always implement automatic fail-safe rollback on startup failure, core crash, or shutdown so device networking is never stranded. Follow the Android 16 GKI 6.12 kernel and Mihomo constraints in `docs/ARCHITECTURE.md` §3 & §5 (`xt_addrtype` best-effort only, full-label DNS wildcards).
  - Persist configuration and subscription state atomically (`temp -> fsync -> rename`).
- **Privacy**: Never log or persist real subscription URLs, credentials, or personal paths in tests or fixtures.
- **Verification**: Run `mise run daemon:check` (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`).
