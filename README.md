# SideVeil Proxy (`sideveil.proxy`)

SideVeil Proxy is an official proxy plugin and KernelSU module for [SideVeil](https://github.com/pochita/sideveil), providing a high-performance, resilient transparent proxy powered by the ClashMeta (Mihomo) core.

## Features

- **Embedded Mihomo Core**: Bundles pre-compiled `aarch64-linux-android` ClashMeta (Mihomo) binary, managed without manual binary downloads.
- **Android 16 Safe TUN Routing**: Utilizes policy routing (custom routing table `2024`, `fwmark`, and policy rules) with dedicated `SIDEVEIL_PROXY_OUT` / `SIDEVEIL_PROXY_PRE` iptables chains.
- **Fail-Safe Automatic Rollback**: Continuous health checks ensure iptables and route rules are rolled back immediately on abnormal termination, preventing device network blackouts.
- **Native Glass Drawer WebUI**: Built with React 19, TypeScript, and `@pochita/ui` for seamless visual integration with SideVeil's glassmorphism drawer surface (`native-glass`).
- **Low Overhead Rust Daemon**: `sideveil-proxy-daemon` supervises Mihomo process lifecycle, watches socket events, and bridges UDS IPC with SideVeil Core Hub.

## Directory Structure

For detailed process topology, Android 16+ dual-stack TUN routing, IPC contracts, and WebUI architecture, see [ARCHITECTURE.md](ARCHITECTURE.md).

```
sideveil-proxy/
├── AGENTS.md                 # Agent guidelines and architectural invariants
├── ARCHITECTURE.md           # System navigation map, routing matrix, and IPC contracts
├── build.sh                  # KernelSU module package builder
├── customize.sh              # KernelSU installer script
├── daemon/                   # Rust proxy supervisor workspace
│   ├── crates/proxy-core/
│   └── crates/sideveil-proxy-daemon/
├── mise.toml                 # Mise task configuration
├── module.prop               # KernelSU module metadata
├── plugin/
│   ├── manifest.json         # SideVeil plugin manifest
│   └── web/                  # WebUI compiled distribution output
├── reload.sh                 # Hot-reload development deployment script
├── scripts/
│   ├── aarch64-android-linker.sh # Clang linker wrapper for NDK
│   └── fetch-mihomo.sh       # Fetch and extract Mihomo arm64 release
├── service.sh                # Late-start boot supervisor script
├── uninstall.sh              # KernelSU removal and routing teardown
└── webui/                    # React 19 + Vite WebUI frontend source
```

## Prerequisites

- Linux x86_64 build host
- Rust 1.88+ with `aarch64-linux-android` target installed (`rustup target add aarch64-linux-android`)
- Android NDK (API 26+) configured via `ANDROID_HOME` or `ANDROID_NDK_HOME`
- `mise` (or Node.js 22+ with `pnpm 12.22.0`)
- Python 3

## Build Instructions

1. **Run Quality Gates**:
   ```bash
   mise run check
   ```

2. **Build KernelSU Zip**:
   ```bash
   bash build.sh
   # Or via mise
   mise run build
   ```
   The packaged flashable zip will be generated at `out/sideveil-proxy.zip`.

## Installation & Deployment

### Install via KernelSU / APatch / Magisk
Flash `out/sideveil-proxy.zip` via KernelSU Manager or APatch / Magisk app and reboot the device.

### Development Hot-Reload
To quickly deploy changes to an active device over Strata container SSH or direct host connection:
```bash
# Full deploy (daemon + WebUI)
bash reload.sh --ssh root@device-ip

# Frontend WebUI only
bash reload.sh --ssh root@device-ip --webui-only

# Rust daemon only
bash reload.sh --ssh root@device-ip --daemon-only
```
