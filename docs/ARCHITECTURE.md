# SideVeil Proxy (`sideveil.proxy`) — Architecture Map

`sideveil-proxy` is a standalone KernelSU module (`sideveil_proxy`) and SideVeil drawer plugin (`sideveil.proxy`). It supervises a bundled `aarch64-linux-android` ClashMeta (Mihomo) core, manages Android 16+ dual-stack TUN policy routing with automatic fail-safe rollback, and renders a 340dp `native-glass` WebUI over SideVeil Core Hub IPC.

## 1. System Scope & File Ownership Map

### Rust Workspace (`daemon/`)

| Crate / File | Primary Responsibility |
| --- | --- |
| `daemon/crates/proxy-core/src/lib.rs` | Shared constants (`PLUGIN_ID`, `DEFAULT_MIXED_PORT = 7890`, `DEFAULT_CONTROLLER_PORT = 19090`, delay defaults). |
| `daemon/crates/proxy-core/src/types.rs` | Domain models (`ProxyMode`, `RoutingMode`, `ProxyStatusResponse`, `ProxyGroupView`, `ProxyNodeView`, `SubscriptionSummary`, `SubscriptionUserInfo`). |
| `daemon/crates/proxy-core/src/rpc.rs` | Single source of truth for the 26 JSON-RPC 2.0 method names, 2 event names, and request/response DTOs (generated from `contracts/proxy.contract.json`). |
| `daemon/crates/proxy-core/src/state.rs` | `PersistedState` schema, path-traversal-safe subscription IDs (`[a-z0-9_-]`), atomic file writes (`tmp -> fsync -> rename`), auto-refresh boundary checks. |
| `daemon/crates/proxy-core/src/subscription.rs` | ClashMeta YAML validation (`proxies` / `proxy-providers`), `Subscription-Userinfo` parsing, URL validation and credential/token redaction. |
| `daemon/crates/proxy-core/src/groups.rs` | Offline strategy group extraction for pre-start UI preview and YAML declaration order preservation. |
| `daemon/crates/proxy-core/src/config_gen.rs` | Hardened runtime `config.yaml` synthesizer preserving user proxies, groups, providers, and rules while enforcing Android/SideVeil invariants. |
| `daemon/crates/sideveil-proxy-daemon/src/main.rs` | CLI parsing (`--hub-socket`, `--data-dir`, `--mihomo-bin`, `--rollback-only`), startup restore, auto-refresh loop, `SIGTERM`/`SIGINT` shutdown. |
| `daemon/crates/sideveil-proxy-daemon/src/controller.rs` | `ProxyController` state slot, serialized `lifecycle_lock`, RPC dispatcher, and broadcast event emitters. |
| `daemon/crates/sideveil-proxy-daemon/src/controller/lifecycle.rs` | Core start/stop/reload, monotonic `generation` guard against stale crash callbacks, CSPRNG secret generation, TUN activation and canary fallback. |
| `daemon/crates/sideveil-proxy-daemon/src/controller/nodes.rs` | Live/offline node listing, persisted node selection, validated probe URL and clamped delay testing. |
| `daemon/crates/sideveil-proxy-daemon/src/controller/subscriptions.rs` | Subscription import/refresh/select/delete, scheduled auto-refresh, and active-subscription deletion recovery. |
| `daemon/crates/sideveil-proxy-daemon/src/mihomo_proc.rs` | `PR_SET_PDEATHSIG(SIGTERM)` spawn, `SYS_pidfd_open` exit watcher, and non-blocking `stderr` ring-buffer drain task. |
| `daemon/crates/sideveil-proxy-daemon/src/hub_client.rs` | `sideveil-plugin-sdk` client (`PluginBackendRunner` / `PluginRpcHandler` / `CancellationToken`) handling `hub.sock` NDJSON framing, 10 MiB cap, reconnect backoff, and reliable event push. |
| `daemon/crates/sideveil-proxy-daemon/src/mihomo_api.rs` | Loopback Bearer-authenticated REST client (`127.0.0.1:19090`) and group view builder. |
| `daemon/crates/sideveil-proxy-daemon/src/fetcher.rs` | Shared `reqwest::Client` subscription fetcher with streaming 8 MiB byte cap and redirect target re-validation. |
| `daemon/crates/sideveil-proxy-daemon/src/routing.rs` | Idempotent IPv4/IPv6 policy routing & netfilter executor (`iptables -w 5`), TUN interface waiter, and 3s TCP canary probe. |
| `daemon/crates/sideveil-proxy-daemon/src/routing/plan.rs`, `plan/{mangle,filter}.rs`, `apps.rs` | Pure, unit-tested command planner for IPv4/IPv6 mangle/filter apply & rollback, multi-user `--uid-owner` app split-tunneling, and GKI 6.12 `xt_addrtype` fallback. |
| `daemon/crates/sideveil-proxy-daemon/src/{diagnostics,smart_toggle}.rs`, `controller/telemetry.rs` | 6-item live proxy diagnostics, OpenClash-aware smart auto-toggle, and real-time traffic/connection management. |

### WebUI, Manifest & Module Scripts

| File / Directory | Primary Responsibility |
| --- | --- |
| `module/plugin/manifest.json`, `webui/src/manifest.ts` | Dual-mirrored plugin descriptor (`id: sideveil.proxy`, `backend: uds-native`, `capabilities: ["haptics", "toast", "clipboard", "network-context"]`, `widthDp: 344`). Verified identical by `webui/test/contracts.test.mjs`. |
| `webui/src/ProxyPluginApp.tsx` | Drawer root provider stack (`ThemeProvider`, `ToastProvider`, `SideVeilPluginProvider`) and 4-tab swipeable shell (`nodes`, `activity`, `subscriptions`, `settings`). |
| `webui/src/types.ts`, `webui/src/useProxyRpc.ts` | Generated TypeScript RPC contracts mirroring `proxy-core` and zero-re-render `useTypedPluginClient` invokers. |
| `webui/src/useProxyController.ts`, `useProxyNodeActions.ts`, `useProxyTelemetry.ts`, `nodeState.ts` | Drawer controller state, event subscriptions, live traffic/connection polling, and immutable in-place node/delay patching. |
| `webui/src/components/{StatusBarCard,NodesTab,NodeRowCard,ActivityTab,ConnectionsCard,DiagnosticsCard,SubscriptionsTab,SettingsTab,AppRoutingCard}.tsx` | Compact 344dp `native-glass` presentation components (Simplified Chinese `zh-CN` UI copy). |
| `module/{module.prop,service.sh,customize.sh,uninstall.sh}`, `out/stage/geodata/` | Module metadata, boot supervisor (root cgroup, rotating stderr log, crash rollback), KSU upgrade asset cleanup, bundled `country.mmdb`/`geosite.dat`, and full teardown. |
| `scripts/{build,reload,fetch-mihomo,aarch64-android-linker}.sh`, `mise.toml` | Quality gates, NDK cross-compile, version-cached Mihomo fetch (`out/cache/`), module zip packaging (`out/`), and SSH/ADB hot-reload. |

## 2. Process Topology & Supervision

```mermaid
flowchart TD
    KSU["KernelSU late-start (service.sh / --now)"] -->|"escape to root cgroup + supervisor.pid"| SUP["service.sh supervisor loop"]
    SUP -->|"spawn + rotating stderr log"| DAEMON["sideveil-proxy-daemon (uid 0)"]
    SUP -.->|"on daemon crash: --rollback-only before backoff"| NET["Linux netfilter + ip/ip6 rules (table 2024)"]
    DAEMON -->|"PR_SET_PDEATHSIG(SIGTERM) + pidfd + stderr ring"| MIHOMO["bin/mihomo (ClashMeta core)"]
    DAEMON <-->|"HTTP + CSPRNG Bearer token (127.0.0.1:19090)"| MIHOMO
    DAEMON -->|"apply / canary probe / idempotent rollback"| NET
    DAEMON <-->|"NDJSON UDS: UdsClientHello -> RPC & Events"| HUB["sideveild (/data/system/sideveil/run/hub.sock)"]
    HUB <-->|"SideVeil Host Bridge"| WEBVIEW["Drawer WebView (plugin/web/, 340dp native-glass)"]
```

- **Root Cgroup Isolation**: `service.sh` and `reload.sh` write the supervisor PID into `/sys/fs/cgroup/cgroup.procs` (plus `/dev/cpuctl/cgroup.procs` and `/dev/cpuset/cgroup.procs` when writable) so Android `freezer` and LMK cannot suspend packet forwarding.
- **Deadlock-Free Child Supervision (`mihomo_proc.rs`)**:
  - Installs `PR_SET_PDEATHSIG(SIGTERM)` via `pre_exec` so an abrupt daemon exit terminates Mihomo automatically.
  - Watches process exit via `SYS_pidfd_open` wrapped in Tokio `AsyncFd` (zero polling).
  - Drains child `stderr` continuously in a background task into a bounded ring buffer (64 lines / 8 KiB) so Mihomo can never block on a full 64 KiB pipe; recent lines are attached to startup/crash diagnostics.
- **Serialized Lifecycle & Generation Guard (`controller.rs`, `controller/lifecycle.rs`)**:
  - `ProxyController` holds an async `lifecycle_lock: tokio::sync::Mutex<()>` serializing `setEnabled`, `setRoutingMode`, `rollbackNetwork`, config reload, subscription-delete stop/reload, and unexpected-exit recovery.
  - Each spawned `ManagedMihomo` is paired with a monotonic `generation: u64`; `on_unexpected_exit(gen)` acquires `lifecycle_lock` and becomes a strict no-op if the slot was already stopped or replaced by a newer healthy process.
  - Failure in `wait_for_mihomo_ready` explicitly stops and awaits child termination before returning an error.

## 3. Android 16+ Dual-Stack TUN Routing & Fail-Safe Rollback

Pure command sequences are built and unit-tested in `routing/plan.rs` (`plan/mangle.rs`, `plan/filter.rs`) and executed by `routing.rs` via `iptables-legacy -w 5` / `ip6tables-legacy -w 5` (falling back to `iptables` / `ip6tables`).

| Layer | IPv4 Configuration | IPv6 Configuration | Safety Invariant |
| --- | --- | --- | --- |
| TUN Interface | `sideveil-tun0` (configured `inet4-address: 172.19.0.1/30`; under Mihomo `fake-ip-range: 198.18.0.1/16`, kernel assigns `198.18.0.1/30` automatically; `mtu: 1500`, `stack: mixed`, `auto-route: false`) | Shared `sideveil-tun0` (`inet6-address: fdfe:dcba:9876::1/126`, `ipv6: true`, `fake-ip-range6: fc00::/18`) | Full IPv4+IPv6 dual-stack; Mihomo creates the device while daemon owns all Linux policy routing. |
| Policy Table & Rule | `ip route replace default dev sideveil-tun0 table 2024`; `ip rule add fwmark 0x00400000/0x0ff00000 lookup 2024 pref 9000` | `ip -6 route replace default dev sideveil-tun0 table 2024`; `ip -6 rule add fwmark 0x00400000/0x0ff00000 lookup 2024 pref 9000` | **`pref 9000` beats Android `netd` explicit-network rules (`pref 13000`/`14000`)** so `Network.bindSocket()` clients (Google Cronet, GMS, Play, Chrome) enter TUN instead of leaking Fake-IPs to physical gateways. Cleanup also removes legacy `pref 15000`, `0xfff00000`, and residual `oif sideveil-tun0 lookup 2022` rules. |
| High-Bit Fwmarks | TUN `0x0040_0000`, Mihomo bypass `0x0020_0000`, mask `0x0ff0_0000` | Identical (`0x0040_0000` / `0x0020_0000` / `0x0ff0_0000`) | Preserves Android `netd` low 20 bits (`0x000fffff`) and OEM/ColorOS `wakeupctrl` top bits (`0xf000_0000`, e.g. `0x8000_0000`); rollback matches exact `fwmark` + `table` on deletion. |
| Mangle & Filter Chains | `SIDEVEIL_PROXY_OUT` / `SIDEVEIL_PROXY_PRE` (mangle) + `SIDEVEIL_PROXY_FLT` (`filter OUTPUT`) | Mirror IPv6 mangle & filter chains in `ip6tables-legacy` | Hijacks `udp/tcp --dport 53` into TUN after loopback `RETURN` and strictly **before** private LAN `BYPASS_CIDRS` (so Wi-Fi router DNS enters Mihomo); filter chain actively `REJECT`s non-proxy `tcp/udp 853`, IPv6 link-local DNS (`fe80::/10:53`), and optionally `udp/443` QUIC. |
| Bypasses, Fake-IP Order & App Routing | Mark `0x0020_0000`, `-m socket -j RETURN`, ifaces (`lo`, `ovnet0`, `vgate0`, `tun+`, `wg+`, `tailscale+`, `sideveil-tun0`), TCP ports (`22`, `2222`, `5555`), multi-user `--uid-owner` rules, RFC1918/loopback/CGNAT/multicast | Same bypasses, with `fe80::/10:53` `RETURN` in mangle (rejected in filter) and **`fc00::/18` (IPv6 Fake-IP) marked strictly BEFORE `fc00::/7` (ULA) bypass**, plus `::1/128`, `fe80::/10`, `ff00::/8` | Prevents proxy loops, preserves external VPNs and Strata SSH/ADB without leaking DNS over `853` or router LAN DNS, and switches effective DNS to `redir-host` + sniffer when per-app split-tunneling is active. |

### Empirical Android 16 / GKI 6.12 & Mihomo Findings
- **Missing `xt_addrtype` on Stock GKI 6.12**: Android 16 GKI 6.12 kernels omit `xt_addrtype` from `/proc/net/ip_tables_matches`. `plan/mangle.rs` therefore relies on mandatory `-m socket -j RETURN` and applies `-m addrtype --dst-type LOCAL` strictly as best-effort so missing `xt_addrtype` never triggers a TUN rollback.
- **Mihomo `fake-ip-filter` Wildcard Grammar**: Mihomo `v1.19+` requires `*` wildcards to occupy an entire DNS label (partial wildcards like `alt*-mtalk.google.com` fail `mihomo -t` startup validation). Always enumerate explicit labels (`alt1-mtalk.google.com`–`alt8-mtalk.google.com`) or full-label domain wildcards (`+.oppomobile.com`, `+.svr.oplus.com`) and verify generated configs with `mihomo -t`.

### Fail-Safe Rollback Matrix

| Trigger | Rollback & Recovery Behavior |
| --- | --- |
| `apply_tun_routing` error or 3s `canary_probe(127.0.0.1:<mixed_port>)` failure | Immediate `rollback_tun_routing()`; core remains alive in local fallback (`fallbackActive: true`, `lastError` set). |
| Unexpected Mihomo exit (`pidfd` readable) | Generation-guarded `rollback_tun_routing()`, clear active process/API slot, set `fallbackActive: false` and `lastError`, emit `STATUS_CHANGED` + `GROUPS_UPDATED`. |
| User disable, `proxy.rollbackNetwork`, `SIGTERM`/`SIGINT` | `rollback_tun_routing()` (detach/flush/delete IPv4+IPv6 chains -> exact `fwmark`+`table 2024` rule delete -> flush IPv4+IPv6 table 2024 -> 80ms `prohibit 198.18.0.0/15` pulse for stale Fake-IP sockets), then stop Mihomo. |
| Daemon crash under `service.sh` | Supervisor invokes `sideveil-proxy-daemon --rollback-only` before backoff restart. |
| Module removal (`uninstall.sh`) | Stops supervisor pidfile + daemon/mihomo, invokes `--rollback-only`, and runs direct `iptables-legacy`/`ip6tables-legacy` + `ip`/`ip -6` rule/table fallback cleanup. |

## 4. Wire Protocol & Contract Surface

### Hub UDS Framing (`hub_client.rs`)
- Connects to `/data/system/sideveil/run/hub.sock` with a connect/handshake timeout (`5s`), sends NDJSON `UdsClientHello::PluginBackend { pluginId: "sideveil.proxy", packageName: null }`, and verifies `UdsHandshakeAck`.
- Owns the line reader outside `tokio::select!` (cancellation-safe) with an explicit frame size cap (`2 MiB`), logs malformed JSON frames instead of dropping silently, and resets reconnect backoff (`1s -> 8s`) after a healthy session.

### Mihomo REST Boundary (`mihomo_api.rs`)
- Loopback-only `http://127.0.0.1:19090` authenticated with a per-launch OS CSPRNG Bearer secret (`/dev/urandom`).
- Endpoints: `GET /version`, `PATCH /configs`, `PUT /configs?force=true`, `GET /proxies`, `PUT /proxies/{group}`, `GET /proxies/{node}/delay`, `GET /group/{group}/delay`. Both single-node and group delay treat `delay == 0` as unreachable (`None`).

### JSON-RPC 2.0 Surface (`proxy-core/src/rpc.rs` <-> `webui/src/{types,useProxyRpc}.ts`)

| Method / Event | Params / Payload | Response | Key Contract Rules |
| --- | --- | --- | --- |
| `proxy.getStatus` | none | `ProxyStatusResponse` | Reports `running`, `coreAvailable`, `coreVersion`, `proxyMode`, `routingMode`, `fallbackActive`, `mixedPort`, `autoUpdateHours`. |
| `proxy.setEnabled` | `{ enabled }` | `ProxyStatusResponse` | Serialized via `lifecycle_lock`; emits `STATUS_CHANGED` and `GROUPS_UPDATED`. |
| `proxy.setMode` | `{ mode }` | `ProxyStatusResponse` | Updates persisted mode (`rule`/`global`/`direct`) and live Mihomo via `PATCH /configs`. |
| `proxy.setRoutingMode` | `{ routingMode }` | `ProxyStatusResponse` | Restarts core under `lifecycle_lock` when running (`tun`/`local`). |
| `proxy.setAutoUpdate` | `{ hours }` | `ProxyStatusResponse` | Default `24` hours; `0` disables scheduled background refresh. |
| `proxy.rollbackNetwork` | none | `ProxyStatusResponse` | Stops core, runs full rollback, clears `enabled` and `fallbackActive`. |
| `subscription.list` | none | `SubscriptionListResponse` | Returns redacted summaries (`displayUrl`: `scheme://host[:port]`) and `activeId`. |
| `subscription.import` | `{ name, url?, rawYaml? }` | `SubscriptionImportResponse` | Fetches URL with 8 MiB streaming cap & redirect re-validation, validates YAML, saves atomically. |
| `subscription.refresh` | `{ id }` | `SubscriptionRefreshResponse` | Re-fetches remote URL, updates metadata, reloads Mihomo if active and running. |
| `subscription.select` | `{ id }` | `ProxyStatusResponse` | Clears saved node selections on switch, reloads live core if running, emits status + groups. |
| `subscription.delete` | `{ id }` | `SubscriptionListResponse` | Deletes YAML/metadata; if active while running, reloads next active or stops cleanly and emits `STATUS_CHANGED`. |
| `nodes.list` | none | `NodesListResponse` | `live: boolean` (required). Live from Mihomo when running; static YAML preview when stopped. `Fallback` groups have `selectable: false`. |
| `nodes.select` | `{ group, node }` | `SelectNodeResponse` | Applies to Mihomo when running and persists in `selectedNodes` for replay across restarts. |
| `nodes.testDelay` | `{ node, url?, timeoutMs? }` | `TestDelayResponse` | Validates `http`/`https` probe URL and clamps `timeoutMs` (`500..=15000`). |
| `nodes.testGroupDelay` | `{ group, url?, timeoutMs? }` | `TestGroupDelayResponse` | Same URL validation and timeout clamping; `0` delay normalized to `null`. |
| Event `proxy.statusChanged` | `ProxyStatusResponse` | push | Emitted on every lifecycle, mode, routing, rollback, and active-subscription transition. |
| Event `proxy.groupsUpdated` | `NodesListResponse` | push | Emitted on start/stop, subscription import/select/refresh/delete, and config reload. |

## 5. State Persistence & YAML Synthesis Pipeline

```mermaid
flowchart LR
    SRC["Remote URL (fetcher.rs, 8 MiB streaming cap) or Raw YAML"] --> PARSE["parse_clash_yaml (subscription.rs)"]
    PARSE --> DISK["subscriptions/<id>.yaml + state.json (tmp -> fsync -> rename)"]
    DISK --> GEN["synthesize_mihomo_config (config_gen.rs)"]
    GEN --> CFG["runtime/config.yaml (hardened invariants)"]
    CFG --> RUN["mihomo -d runtime -f runtime/config.yaml"]
```

- **Storage Layout (`/data/system/sideveil/data/sideveil.proxy`, mode `0700`, owner `0:0`)**:
  - `state.json`: `PersistedState` (`enabled`, `proxyMode`, `routingMode`, `mixedPort`, `autoUpdateHours: 24`, `activeSubscriptionId`, `subscriptions[]`, `selectedNodes`). Persistence errors are logged or returned instead of silently ignored.
  - `subscriptions/<id>.yaml`: Raw validated ClashMeta profile (`[a-z0-9_-]` ID check blocks path traversal).
  - `runtime/config.yaml`: Ephemeral synthesized configuration regenerated on every core start or reload.
- **Hardened Synthesis & Profile Seam (`config_gen.rs`)**:
  - Preserves user `proxies`, `proxy-groups`, `proxy-providers`, `rule-providers`, and `rules`.
  - Future profile extensions (custom rule overlays, per-app split-tunnel policies) attach cleanly to `RuntimeConfigOptions` without changing stored subscription files.

| Synthesized YAML Key | Enforced Value | Rationale |
| --- | --- | --- |
| `allow-lan`, `bind-address` | `false`, `"127.0.0.1"` | Prevents accidental LAN exposure on untrusted Wi-Fi. |
| `external-controller`, `secret` | `"127.0.0.1:19090"`, OS CSPRNG token | Loopback-only authenticated Mihomo control plane. |
| `ipv6`, `unified-delay`, `tcp-concurrent` | `true`, `true`, `true` | Dual-stack outbound dialing and fast node handshakes. |
| `find-process-mode` | `"off"` | Avoids Android procfs scan overhead and SELinux denials. |
| `routing-mark` | `0x0020_0000` (TUN only; removed in `local`) | Loops Mihomo outbound sockets past `SIDEVEIL_PROXY_OUT`. |
| `tun` | `device: sideveil-tun0`, `inet4-address: [172.19.0.1/30]` (kernel assigns `198.18.0.1/30` when `fake-ip-range: 198.18.0.1/16` is active), `inet6-address: [fdfe:dcba:9876::1/126]`, `mtu: 1500`, `stack: mixed`, `auto-route: false`, `dns-hijack: [any:53, tcp://any:53]` | Full dual-stack TUN while daemon retains deterministic routing and rollback control. |
| `dns` | `listen: 127.0.0.1:1053`, `ipv6: true`, `fake-ip-range6: fc00::/18`, `respect-rules: true`, `store-fake-ip`, Android/GMS/FCM/ColorOS `fake-ip-filter`, strips `system` from `default-nameserver` | Prevents Android bionic `resolv.conf` failures, DNS leaks, and Fake-IP blackholes across GMS/FCM; preserves subscription `nameserver-policy`. |

## 6. WebUI Hook Architecture & `native-glass` 340dp Rules

- **Provider & Bridge Stack (`ProxyPluginApp.tsx`)**: `ThemeProvider` (`coloros-glass`, `native-glass`) -> `ToastProvider` -> `SideVeilPluginProvider` with `allowedOrigins: [resolvePluginOrigin(PROXY_PLUGIN_MANIFEST.id)]` and `createMockProxyHandlers()` fallback for browser preview.
- **Component Tree**:
  - `StatusBarCard.tsx`: Top-level enable toggle, active subscription badge, proxy mode segmented control (`rule` / `global` / `direct`), and fallback/error banner.
  - `NodesTab.tsx` + `NodeRowCard.tsx`: Strategy group selector, delay-sorted node list, live vs. offline preview indicator, and per-node / per-group latency triggers.
  - `SubscriptionsTab.tsx`: Subscription cards with redacted `displayUrl`, traffic/expiry progress, import sheet (URL or raw YAML), refresh/delete actions, and auto-update interval selector.
  - `SettingsTab.tsx`: Routing mode switch (`tun` / `local`), Mihomo core availability/version row, mixed port readout, and manual emergency rollback button.
- **Hook Responsibilities**:
  - `useProxyRpc.ts`: Zero-re-render typed RPC invokers backed by `useTypedPluginClient<ProxyRpcMethodMap, ProxyEventPayloadMap>` (`25s` per-method timeout for lifecycle, subscription network I/O, and group latency probes).
  - `useProxyController.ts`: Owns `status`, `subscriptions`, active tab, and `proxy.statusChanged` / `proxy.groupsUpdated` event listeners.
  - `useProxyNodeActions.ts` + `nodeState.ts`: Immutable in-place node selection and latency patching (`patchSelectedNode`, `patchNodeDelay`, `patchGroupDelays`, `sortNodesByDelay`) avoiding full-list refetch thrash.
  - `useSyncedTheme.ts`: Syncs host theme and color mode from `config.get` (`{ panel: { themeId, colorMode } }`).
- **Drawer & Quality Constraints**:
  - Built for the 340dp drawer width (`max-w-[340px]` browser preview frame) using semantic CSS tokens only (`--surface-*`, `--text-*`, `--border-hairline`, `--glass-divider`, `--accent`).
  - Simplified Chinese (`zh-CN`) for user-facing labels and localized errors; `aria-label` on interactive controls; zero direct `window.__POCHITA_HOST__` / `window.ksu` / `window.postMessage` access; `<= 300` lines per source file (`400` hard limit checked by `webui/test/standards.test.mjs`).

## 7. Verification & Hot-Reload Workflows

```bash
# 1. Full Rust + WebUI quality gate (fmt, clippy -D warnings, cargo test, biome, tsc, vite build, node tests)
mise run check

# 2. Build flashable KernelSU zip (runs daemon:check, NDK build, Mihomo fetch, webui check)
bash scripts/build.sh

# 3. Hot-reload onto an active Android device (SSH, ADB serial, or on-device local)
bash scripts/reload.sh --ssh <host> [--webui-only | --daemon-only] [--skip-build]
bash scripts/reload.sh --adb <serial> [--webui-only | --daemon-only] [--skip-build]
```

- **Quality Gate (`mise run check`)**:
  - `mise run daemon:check`: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
  - `mise run webui:check`: `pnpm lint` (Biome), `pnpm typecheck` (`tsc --noEmit`), `pnpm build` (Vite -> `out/stage/plugin/web/`), `pnpm test` (`node --test`).
- **KernelSU Packaging (`bash scripts/build.sh` / `mise run build`)**: Runs `daemon:check`, cross-compiles `sideveil-proxy-daemon` for `aarch64-linux-android`, fetches version-pinned `out/stage/bin/mihomo` (`out/cache/mihomo-${MIHOMO_VERSION}-android-arm64-v8`), runs `pnpm check`, and packages `out/sideveil-proxy.zip`.
- **On-Device Hot-Reload (`bash scripts/reload.sh`)**: Supports `--ssh <target>`, `--adb <serial>` (isolated SSH forward with `su` fallback), and `--local`, plus `--webui-only`, `--daemon-only`, and `--skip-build`; uses `mise exec --` for local builds when available and restarts `service.sh --now` inside the root cgroup.
