# SideVeil Proxy Rust Daemon Guidelines

Applies to `daemon/`.

- **Module Layout & Size**: Never use `mod.rs` (prefer `foo.rs` + sibling `foo/bar.rs`). Keep source files `<= 300` lines (hard limit `400`).
- **Safety & Reliability**: Document every `unsafe` block with `// SAFETY:`. Never use `.unwrap()` or `.expect()` in runtime code paths after startup (tests excluded).
- **IPC, Routing & Fail-Safe Rollback**:
  - Authenticate UDS peers via kernel `SO_PEERCRED` where applicable and respect SideVeil hub protocol contracts.
  - Ensure TUN setup and policy routing (table 2024 / fwmark) always implement automatic fail-safe rollback on startup failure, core crash, or shutdown so device networking is never stranded.
  - Persist configuration and subscription state atomically (`temp -> fsync -> rename`).
- **Privacy**: Never log or persist real subscription URLs, credentials, or personal paths in tests or fixtures.
- **Verification**: Run `mise run daemon:check` (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`).
