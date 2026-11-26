# SideVeil Proxy (`sideveil.proxy`)

SideVeil Proxy is an official proxy plugin and KernelSU module for [SideVeil](https://github.com/5jona/sideveil), providing a high-performance, resilient transparent proxy powered by the ClashMeta (Mihomo) core.

## Features

- **Embedded Mihomo Core**: Bundles a pre-compiled `aarch64-linux-android` ClashMeta (Mihomo) binary fetched deterministically by `scripts/fetch-mihomo.sh`.
- **Android 16+ Dual-Stack TUN Routing**: Uses idempotent IPv4/IPv6 policy routing (table `2024`, `fwmark`, and dedicated `SIDEVEIL_PROXY_OUT` / `SIDEVEIL_PROXY_PRE` netfilter chains).
- **Fail-Safe Automatic Rollback**: Startup TCP canary checks and process-exit monitoring roll back routes and netfilter rules immediately on failure, preventing device network blackouts.
- **Dual-Stack Pure-TUN & Per-App Split-Tunneling**: Uses idempotent IPv4/IPv6 policy routing (`sideveil-tun0`, table `2024`, `fwmark`, `pref 9000`) with Private DNS downgrade, QUIC control, multi-user per-app Bypass/Allowlist split-tunneling, and live-configurable TUN stack, DNS mode, sniffer, LAN sharing, mixed port, and log level.
- **Connection Test Center & Core Updater**: Provides an 8-site concurrent reachability matrix, direct vs. proxy egress IP comparison, 6-item live diagnostics, active connection inspection, and atomic Mihomo core online updates (`stable`/`alpha`) with automatic backup rollback.
- **Dual-Surface WebUI**: Built with React 19, TypeScript, Tailwind CSS v4, and `@gojona/*` packages (`@gojona/ui`, `@gojona/bridge`, `@gojona/sideveil-sdk`, `@gojona/config`, `@gojona/contracts-gen`) targeting both SideVeil's lightweight 344dp `native-glass` quick-control drawer (`plugin/web/`) and the full 4-tab KernelSU Manager WebUI (`webroot/`).
- **Low-Overhead Rust Daemon**: `sideveil-proxy-daemon` supervises Mihomo (`PR_SET_PDEATHSIG` + `pidfd`), enforces contract-first JSON-RPC 2.0 schemas, serves SideVeil Core Hub over `hub.sock` (`sideveil-plugin-sdk`), and serves KernelSU Manager over a `SO_PEERCRED uid == 0` local control UDS.

## Directory Structure

For detailed process topology, Android 16+ dual-stack TUN routing, IPC contracts, and WebUI architecture, see [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

```
sideveil-proxy/
├── .github/workflows/        # Standalone CI and tagged release workflows
├── AGENTS.md                 # Agent guidelines and architectural invariants
├── LICENSE                   # GNU General Public License v3.0
├── contracts/                # Contract-first IDL, JSON Schema, and golden fixtures
├── daemon/                   # Rust proxy supervisor workspace
│   ├── crates/proxy-core/
│   └── crates/sideveil-proxy-daemon/
├── docs/
│   ├── ARCHITECTURE.md       # System navigation map, routing matrix, and IPC contracts
│   └── CHANGELOG.md          # Release history
├── mise.toml                 # Mise task configuration
├── module/                   # KernelSU module static files (module.prop, *.sh, plugin/manifest.json)
├── out/                      # Gitignored cache (out/cache/), staging (out/stage/) & ZIPs
├── scripts/
│   ├── aarch64-android-linker.sh # Clang linker wrapper for NDK
│   ├── build.sh              # KernelSU module package builder
│   ├── bump-version.mjs      # Cross-stack version sync & validation
│   ├── fetch-mihomo.sh       # Fetch and verify Mihomo arm64 release & GeoData
│   └── reload.sh             # Hot-reload development deployment script
└── webui/                    # React 19 + Vite WebUI frontend source
```

## Prerequisites

- Linux x86_64 build host
- Rust 1.88+ with `aarch64-linux-android` target installed (`rustup target add aarch64-linux-android`)
- Android NDK (API 26+; CI uses NDK `30.0.16248370`) configured via `ANDROID_HOME` or `ANDROID_NDK_HOME`
- Node.js 24+ and `pnpm` 12.22.0 (or `mise`)
- Python 3

## Standalone Build & CI

All WebUI dependencies (`@gojona/bridge`, `@gojona/config`, `@gojona/sideveil-sdk`, `@gojona/ui`, and `@gojona/contracts-gen`) are resolved from npm so the repository builds cleanly standalone and in GitHub Actions without any sibling checkout.

1. **Install WebUI Dependencies**:
   ```bash
   pnpm --dir webui install --frozen-lockfile
   ```

2. **Run Full Quality Gates** (contract drift & fixture validation, Rust fmt/clippy/test, WebUI lint/typecheck/build/test):
   ```bash
   mise run check
   ```

3. **Build KernelSU Flashable Zip**:
   ```bash
   bash scripts/build.sh
   # Or via mise
   mise run build
   ```
   The packaged module archive is written to `out/sideveil-proxy.zip`.

GitHub Actions workflows in `.github/workflows/ci.yml` and `.github/workflows/release.yml` automate contract verification, WebUI checks, Rust workspace checks, Android NDK cross-compilation, and tagged release asset publishing (`sideveil-proxy-<tag>.zip` + `SHA256SUMS.txt`).

### Local Co-Development with `sideveil`

When iterating on `sideveil-plugin-sdk` or `sideveil-protocol` in a local sibling checkout of `sideveil`, create an untracked `daemon/.cargo/config.toml` (git-ignored) to override the git dependencies without editing `daemon/Cargo.toml`:

```toml
[patch."https://github.com/5jona/sideveil.git"]
sideveil-plugin-sdk = { path = "../../sideveil/hub/crates/sideveil-plugin-sdk" }
sideveil-protocol = { path = "../../sideveil/hub/crates/sideveil-protocol" }
```

Similarly, set `POCHITA_KIT_ROOT` when developing against a local `gojona-kit` checkout.

## Installation & Deployment

### Install via KernelSU / APatch / Magisk

Flash `sideveil-proxy-<tag>.zip` (from GitHub Releases or local `out/sideveil-proxy.zip`) in KernelSU Manager, APatch, or Magisk and reboot the device.

### Development Hot-Reload

To deploy changes directly to an active device over Strata container SSH, ADB serial, or on-device shell:

```bash
# Full deploy (daemon + WebUI)
bash scripts/reload.sh --ssh root@device-ip

# Frontend WebUI only
bash scripts/reload.sh --ssh root@device-ip --webui-only

# Rust daemon only
bash scripts/reload.sh --ssh root@device-ip --daemon-only
```

## License

SideVeil Proxy is licensed under the **GNU General Public License v3.0 only (`GPL-3.0-only`)**. See [LICENSE](LICENSE) for the full license text.
