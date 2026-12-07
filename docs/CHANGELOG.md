# Changelog

All notable changes to SideVeil Proxy (`sideveil.proxy`) are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.3.1] - 2026-12-07

### Changed

- Aligned frosted-glass theme and kit CSS classes, migrated contract codegen to `gojona-contracts-gen`, and upgraded `@gojona/*` dependencies.
- Bumped SideVeil Proxy module, Rust daemon, plugin manifest, and WebUI versions to `v0.3.1` (`versionCode=301`).

## [0.3.0] - 2026-11-27

### Added

- Converged on pure-TUN dual-stack routing with local `SO_PEERCRED` UDS RPC and split Drawer / KernelSU Manager WebUIs (`AppShell` bottom dock, `^0.3.1` `@gojona/*` packages).
- Added 8-target connectivity matrix, direct vs. proxy egress IP comparison, bounded group delay probing, Mihomo self-update with TOCTOU-safe rollback, and non-destructive `scripts/verify-live.py`.

### Changed

- Upgraded module, Rust daemon, plugin manifest, and WebUI versions to `v0.3.0` (`versionCode=300`).
- Optimized subscription YAML parsing (single-pass config and group order), `proxy-groups` memory allocation, and deferred node-list search filtering (`useDeferredValue`).

### Fixed

- Hardened DNS hijacking (Wi-Fi LAN DNS bypass, IPv6 link-local DNS rejection, `fwmark` mask narrowing, VPN exemption, `table 2022` cleanup) and authenticated local `SO_MARK` BypassRelay with 128-bit CSPRNG Basic auth.
- Fixed Fake-IP leakage under empty allowlists, split-tunnel `redir-host` switching, `service.sh` disabled-mode rollback storms, `--now` `SIGKILL` races, and `nodesLive` desync on panel visibility changes.

## [0.2.0] - 2026-11-25

### Fixed

- Fixed `reload.sh` full-deploy mode to sync `module.prop`, `customize.sh`, and `uninstall.sh` to `/data/adb/modules/sideveil_proxy` so KernelSU module metadata updates without a reboot.
- Rebuilt the drawer WebUI bundle with `@gojona/ui` rapid tab-swipe fixes and `@gojona/bridge` `WebMessageListener` channel prioritization fixes.

### Changed

- Unified module, Rust daemon, plugin manifest, and WebUI versions to `v0.2.0` (`versionCode=200`) and extended `webui/test/contracts.test.mjs` to enforce the `MAJOR * 10000 + MINOR * 100 + PATCH` `versionCode` formula.

## [0.1.0] - 2026-11-24

Initial public release of SideVeil Proxy as a standalone KernelSU module and SideVeil drawer plugin (`sideveil.proxy`).

### Added

- **Rust Proxy Supervisor Daemon (`daemon/`)**:
  - `sideveil-proxy-daemon` supervising a bundled `aarch64-linux-android` ClashMeta (Mihomo) core with `PR_SET_PDEATHSIG`, `pidfd` exit monitoring, bounded non-blocking stderr capture, and `sideveil-plugin-sdk` UDS IPC (`hub.sock`).
  - `proxy-core` crate providing hardened runtime `config.yaml` synthesis, offline strategy-group parsing, URL validation and credential redaction, and atomic state persistence (`tmp -> fsync -> rename`).
- **Android 16+ Dual-Stack TUN Routing & Fail-Safe Rollback**:
  - Idempotent IPv4/IPv6 policy routing (`table 2024`, `fwmark`, `SIDEVEIL_PROXY_OUT` / `SIDEVEIL_PROXY_PRE` chains) with 3-second TCP canary verification and automatic rollback to local mode on failure or unexpected core exit.
- **OpenClash-Inspired Advanced Configuration & Smart Auto-Toggle**:
  - Live-configurable Mihomo runtime options (`tunStack`, `dnsEnhancedMode`, `sniffEnabled`, `allowLan`, `mixedPort`, `logLevel`).
  - OpenClash-aware smart proxy auto-toggle combining default-gateway Clash API detection, trusted Wi-Fi SSID rules, automatic LAN pause / external resume, and manual override preservation.
- **Subscription & Node Management**:
  - Remote URL and raw YAML subscription import with 8 MiB streaming cap, redirect validation, `Subscription-Userinfo` quota/expiry display, and scheduled auto-refresh.
  - Live and offline strategy-group inspection, single-node and full-group latency probing, and persisted node selections.
- **Native Glass 340dp Drawer WebUI (`webui/`)**:
  - React 19 + TypeScript + Tailwind CSS v4 drawer UI built on `@gojona/ui`, `@gojona/bridge`, `@gojona/sideveil-sdk`, and `@gojona/config` (`native-glass` surface).
  - Swipeable three-tab workbench (`nodes`, `subscriptions`, `settings`), persisted per-subscription proxy group card & delay-sort preferences, OpenClash smart-toggle and advanced config cards, and browser preview mock bridge.
- **Contract-First Wire Schema (`contracts/`)**:
  - Single-source `contracts/proxy.contract.json` generating Rust, TypeScript, and JSON Schema 2020-12 artifacts via `@gojona/contracts-gen`, backed by 19 golden positive/negative contract fixtures.
- **Packaging, Tooling & CI**:
  - Standalone KernelSU/APatch/Magisk module builder (`build.sh`), `--ssh` / `--adb` / `--local` hot-reload script (`reload.sh`), `mise` task runner, and GitHub Actions CI & tagged release workflows.
  - Licensed under GNU General Public License v3.0 (`GPL-3.0-only`).

[0.2.0]: https://github.com/5jona/sideveil-proxy/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/5jona/sideveil-proxy/releases/tag/v0.1.0
