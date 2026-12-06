# SideVeil Proxy WebUI Guidelines

Applies to `webui/` and both compiled WebUI outputs (`out/stage/plugin/web/` and `out/stage/webroot/`).

- **Dual-Surface Stack & Build**: Author all UI as React 19 + TypeScript + Tailwind CSS v4 modules using `@gojona/ui`, `@gojona/bridge`, `@gojona/sideveil-sdk`, and `createViteConfig`. Never hand-code standalone inline HTML/CSS/JS bundles.
  - **SideVeil Drawer (`out/stage/plugin/web/`, `vite.config.mjs`)**: `ProxyPluginApp.tsx` using `surface: 'native-glass'` (`344dp`) for fast quick controls (master switch, live speed, proxy mode, foreground app split-tunnel toggle, and strategy group / node quick switching).
  - **KernelSU Manager WebUI (`out/stage/webroot/`, `vite.webroot.config.mjs`)**: `ProxyManagerApp.tsx` using `surface: 'standalone'` with 4-tab bottom navigation (`nodes`, `activity` [Test Center: connectivity matrix, egress IP, diagnostics, connections], `subscriptions`, `settings` [Mihomo core updater, TUN/DNS/QUIC settings, per-app routing, emergency network rollback]).
- **Bridge Abstraction & Zero-Mock Real-Device Invariant**:
  - Never access `window.__GOJONA_HOST__`, `window.__POCHITA_HOST__`, `window.ksu`, or raw `window.postMessage` directly. Route all RPCs, shell execution, and container actions through `@gojona/bridge` and `@gojona/sideveil-sdk`.
  - Construct bridge options via `createProxyBridgeOptions()` in `ksuBridge.ts`: attach `onKsuRpc` (`sideveil-proxy-daemon rpc <method> --params-b64 <b64>`) strictly when `detectRuntime() === 'ksu'`, attach host origin checks when `runtime === 'host'`, and attach mock handlers **only** in browser/mock preview runtimes so real devices never fall back to synthetic data.
  - Short-circuit SideVeil host-only RPCs (e.g., `haptics.trigger`) inside `createKsuRpcHandler` so KernelSU Manager never spawns unnecessary root subprocesses, and launch offline recovery via detached `nohup /system/bin/sh .../service.sh --now >/dev/null 2>&1 </dev/null &`.
- **Semantic Tokens Only**: Never hardcode surface, border, or text hex colors. Bind semantic CSS tokens (`--surface-*`, `--text-*`, `--border-hairline`, `--glass-divider`, `--accent`, `--radius-*`).
- **UI Copy, Accessibility & File Size**: Use Simplified Chinese (`zh-CN`) for user-facing labels and prompts, provide `aria-label` or `aria-labelledby` on every interactive control, and keep authored source/test files `<= 300` lines (hard ceiling `400`).
- **Verification**: Run `mise run webui:check` (`pnpm check` inside `webui/`).
