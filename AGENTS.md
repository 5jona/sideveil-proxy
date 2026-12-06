# SideVeil Proxy (`sideveil.proxy`) — Agent Guidelines

Subsystem-specific rules live in `daemon/AGENTS.md` and `webui/AGENTS.md`.
See `docs/ARCHITECTURE.md` for the full system navigation map, process topology, dual-stack pure-TUN routing matrix, and wire protocol reference.

## Architecture Overview
- **Standalone KernelSU Module**: `sideveil-proxy` is a standalone KernelSU module (`sideveil_proxy`) and SideVeil plugin (`sideveil.proxy`).
- **Core Proxy Daemon (`daemon/`)**: Rust daemon running as `uid 0` supervising ClashMeta (Mihomo) core in strict pure-TUN mode, communicating with SideVeil core hub over UDS (`/data/system/sideveil/run/hub.sock`) and KernelSU WebUI over a privileged local control UDS (`/data/adb/sideveil/run/sideveil-proxy.sock`, `SO_PEERCRED uid == 0`), managing Android 16+ dual-stack TUN policy routing (table 2024 / fwmark) with atomic fail-safe rollback, multi-site connectivity/egress probes, and Mihomo core override/rollback updates.
- **Dual-Surface WebUI Frontend (`webui/`)**: React 19 + TypeScript + Vite frontend using `@gojona/config` (`createViteConfig`), `@gojona/ui`, `@gojona/bridge`, and `@gojona/sideveil-sdk`, compiled into two targets:
  - **SideVeil Drawer (`out/stage/plugin/web/`)**: Lightweight 344dp `native-glass` quick-control overlay (`ProxyPluginApp.tsx`) for master switch, live speed, proxy mode, foreground app split-tunnel toggle, and node switching.
  - **KernelSU Manager WebUI (`out/stage/webroot/`)**: Full 4-tab `standalone` management app (`ProxyManagerApp.tsx`) for nodes, connection test center, subscriptions, and Mihomo core updater & network settings, communicating via `ksuBridge.ts` -> `sideveil-proxy-daemon rpc`.
- **Mihomo Proxy Core (`out/stage/bin/mihomo`)**: Bundled `aarch64-linux-android` binary fetched into `out/cache/` and `out/stage/bin/mihomo` by `scripts/fetch-mihomo.sh`; runtime updates install verified overrides under `/data/system/sideveil/data/sideveil.proxy/bin/mihomo` with automatic backup rollback.

## Engineering Invariants
- **Source File Limit**: Keep every source file `<= 300` lines (hard ceiling `400`). Split large modules or components by cohesion before approaching the limit.
- **Rust Negative Patterns**: Avoid `.unwrap()`/`.expect()` outside tests (propagate typed errors via `?` or explicit fallbacks), never hold `std::sync::Mutex`/`RwLock` guards across `.await`, prefer explicit `enum` state machines over multi-`Option`/multi-`bool` combinations, and default new binary-crate internals to private or `pub(crate)`.
- **Test-Baseline Protection SOP**: Never weaken, relax, or delete existing test assertions to make checks pass; fix the underlying implementation or investigate regressions first.
- **Upstream Kit Boundary**: Treat the external `@gojona/*` workspace (`gojona-kit`) as a read-only dependency from this repository; never modify upstream kit files as a side effect of `sideveil-proxy` tasks.
- **Version & Deploy Parity**: Keep `module/module.prop` (`versionCode = MAJOR*10000 + MINOR*100 + PATCH`), `daemon/Cargo.toml`, `webui/package.json`, `webui/src/manifest.ts`, and `module/plugin/manifest.json` aligned (enforced by `webui/test/contracts.test.mjs`). Keep `scripts/reload.sh` full mode syncing `module/module.prop` and both `plugin/web/` + `webroot/`.
- **Language Policy**: Use objective English for all code, scripts, configurations, comments, commit messages, and engineering documentation. Use Simplified Chinese (`zh-CN`) strictly for user-facing UI labels, descriptions, and error prompts.
- **Privacy & Security Red Line**: Never commit or log real device serial numbers, hardware IDs, private IPs, personal paths, or real proxy/subscription URLs. Always use synthetic/mock data in examples, tests, and documentation.
- **Commit Messages**: Use Conventional Commits (`<type>(<scope>): <imperative summary>`, `<= 72` chars); include 2–5 concise bullets for multi-file or architectural commits. Format via a single heredoc or `git commit -F -` with one blank line after the subject and single-line `- ` bullets without blank lines between bullets or multiple `-m` flags.

## Verification & Build Commands
- Full quality checks: `mise run check` (`version:check`, `contracts:check`, `daemon:check`, and `webui:check`).
- Rust daemon quality gate: `mise run daemon:check` (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`).
- WebUI quality gate: `mise run webui:check` (`pnpm check` inside `webui/`, building both `plugin/web/` and `webroot/`).
- Full KernelSU package build: `bash scripts/build.sh` (produces `out/sideveil-proxy.zip`).
- Development reload: `bash scripts/reload.sh [--ssh <host>] [--webui-only] [--daemon-only]`.
