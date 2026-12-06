# SideVeil Proxy (`sideveil.proxy`) — Architecture Map

`sideveil-proxy` is a standalone KernelSU module (`sideveil_proxy`) and SideVeil plugin (`sideveil.proxy`). It supervises a bundled `aarch64-linux-android` ClashMeta (Mihomo) core in strict pure-TUN mode, manages Android 16+ dual-stack TUN policy routing with automatic fail-safe rollback, and serves two dedicated WebUI surfaces: a lightweight 344dp `native-glass` SideVeil drawer (`plugin/web/`) and a full 4-tab KernelSU Manager WebUI (`webroot/`).

## 1. System Scope & File Ownership Map

### Rust Workspace (`daemon/`)

| Crate / File | Primary Responsibility |
| --- | --- |
| `daemon/crates/proxy-core/src/lib.rs` | Shared constants (`PLUGIN_ID`, `DEFAULT_MIXED_PORT = 7890`, `DEFAULT_CONTROLLER_PORT = 19090`, delay defaults). |
| `daemon/crates/proxy-core/src/types.rs` | Domain models (`ProxyMode`, `AppRoutingMode`, `ProxyStatusResponse`, `ProxySettingsResponse`, `ProxyGroupView`, `ProxyNodeView`, `SubscriptionSummary`, `SubscriptionUserInfo`). |
| `daemon/crates/proxy-core/src/rpc.rs` | Single source of truth for the 30 JSON-RPC 2.0 method names, 2 event names, and request/response DTOs (generated from `contracts/proxy.contract.json`). |
| `daemon/crates/proxy-core/src/state.rs` | `PersistedState` schema, legacy field migration, path-traversal-safe subscription IDs (`[a-z0-9_-]`), atomic file writes (`tmp -> fsync -> rename`), auto-refresh boundary checks. |
| `daemon/crates/proxy-core/src/subscription.rs` | ClashMeta YAML validation (`proxies` / `proxy-providers`), `Subscription-Userinfo` parsing, URL validation and credential/token redaction. |
| `daemon/crates/proxy-core/src/groups.rs` | Offline strategy group extraction for pre-start UI preview and YAML declaration order preservation. |
| `daemon/crates/proxy-core/src/config_gen.rs` | Hardened pure-TUN runtime `config.yaml` synthesizer preserving user proxies, groups, providers, and rules while enforcing Android/SideVeil invariants. |
| `daemon/crates/sideveil-proxy-daemon/src/main.rs` | Dual-mode CLI (`daemon` with `--hub-socket`, `--control-socket`, `--data-dir`, `--mihomo-bin`, `--rollback-only`; and `rpc <method> [--params \| --params-b64 \| --stdin] [--control-socket]`), startup restore, auto-refresh loop, `SIGTERM`/`SIGINT` shutdown. |
| `daemon/crates/sideveil-proxy-daemon/src/local_rpc.rs` | Privileged local UDS JSON-RPC 2.0 server (`/data/adb/sideveil/run/sideveil-proxy.sock`, `0700`/`0600`, `SO_PEERCRED uid == 0`) and built-in CLI client (`run_cli_rpc`, 5s connect / 30s RPC timeout). |
| `daemon/crates/sideveil-proxy-daemon/src/controller.rs` | `ProxyController` state slot, serialized `lifecycle_lock`, 30-method RPC dispatcher, minimal network-switch connection flush, and broadcast event emitters. |
| `daemon/crates/sideveil-proxy-daemon/src/controller/lifecycle.rs` | Pure-TUN core start/stop/reload, monotonic `generation` guard against stale crash callbacks, CSPRNG secret generation, strict TUN activation and fail-safe stop on canary failure. |
| `daemon/crates/sideveil-proxy-daemon/src/controller/nodes.rs` | Live/offline node listing, persisted node selection, validated probe URL and clamped delay testing. |
| `daemon/crates/sideveil-proxy-daemon/src/controller/subscriptions.rs` | Subscription import/refresh/update/select/delete, scheduled auto-refresh, and active-subscription deletion recovery. |
| `daemon/crates/sideveil-proxy-daemon/src/controller/core_update.rs`, `updater.rs`, `updater/{github,download,verify}.rs` | Mihomo core GitHub release check (`stable`/`alpha`), optional mirror prefix, streaming gzip download with progress tracking, SHA-256 + ELF + `mihomo -v` verification, atomic override swap (`mihomo.bak`), hot-restart rollback, and bundled restore. |
| `daemon/crates/sideveil-proxy-daemon/src/connectivity.rs`, `connectivity/egress.rs`, `diagnostics.rs`, `controller/telemetry.rs` | Concurrent 8-site reachability matrix, direct vs. proxy egress IP lookup, 6-item live proxy diagnostics, and real-time traffic/connection management. |
| `daemon/crates/sideveil-proxy-daemon/src/mihomo_proc.rs` | `PR_SET_PDEATHSIG(SIGTERM)` spawn, `SYS_pidfd_open` exit watcher, and non-blocking `stderr` ring-buffer drain task. |
| `daemon/crates/sideveil-proxy-daemon/src/hub_client.rs` | `sideveil-plugin-sdk` client (`PluginBackendRunner` / `PluginRpcHandler` / `CancellationToken`) handling `hub.sock` NDJSON framing, 10 MiB cap, reconnect backoff, network-change flush forwarding, and reliable event push. |
| `daemon/crates/sideveil-proxy-daemon/src/mihomo_api.rs` | Loopback Bearer-authenticated REST client (`127.0.0.1:19090`) and group view builder. |
| `daemon/crates/sideveil-proxy-daemon/src/fetcher.rs` | Shared `reqwest::Client` subscription fetcher with streaming 8 MiB byte cap, bypass relay support, and redirect target re-validation. |
| `daemon/crates/sideveil-proxy-daemon/src/routing.rs`, `routing/plan.rs`, `routing/plan/{mangle,filter}.rs`, `routing/apps.rs` | Pure, unit-tested command planner and idempotent IPv4/IPv6 executor (`iptables-legacy -w 5`) for TUN policy routing, multi-user `--uid-owner` app split-tunneling, 3s TCP canary probe, and atomic rollback. |

### WebUI, Manifest & Module Scripts

| File / Directory | Primary Responsibility |
| --- | --- |
| `module/plugin/manifest.json`, `webui/src/manifest.ts` | Dual-mirrored plugin descriptor (`id: sideveil.proxy`, `backend: uds-native`, `capabilities: ["haptics", "toast", "clipboard", "network-context"]`, `widthDp: 344`). Verified identical by `webui/test/contracts.test.mjs`. |
| `webui/src/ProxyPluginApp.tsx` | Lightweight SideVeil drawer shell (`out/stage/plugin/web/`, `native-glass`) focused on master toggle, live speed, mode switcher, foreground app split-tunnel toggle, and strategy group / node quick switching. |
| `webui/src/ProxyManagerApp.tsx`, `webui/webroot/{index.html,main.tsx}` | Full 4-tab KernelSU Manager WebUI (`out/stage/webroot/`, `standalone`) covering Nodes, Test Center (`activity`), Subscriptions, and Mihomo Core & Network Settings (`settings`), with offline daemon banner and one-tap launcher. |
| `webui/src/ksuBridge.ts`, `webui/src/useProxyDaemonLifecycle.ts` | KernelSU `onKsuRpc` adapter (`sideveil-proxy-daemon rpc <method> --params-b64 <b64>`), runtime-safe `createProxyBridgeOptions()` (no mock fallback on `ksu`/`host`), host-only RPC short-circuit (`haptics.trigger`), and detached `service.sh --now` launcher. |
| `webui/src/types.ts`, `webui/src/useProxyRpc.ts` | Generated TypeScript RPC contracts mirroring `proxy-core` (30 methods, 2 events) and zero-re-render `useTypedPluginClient` invokers. |
| `webui/src/useProxyController.ts`, `useProxyNodeActions.ts`, `useProxyTelemetry.ts`, `useProxyConnectivityTests.ts`, `useCoreUpdater.ts` | Shared state controller, event synchronization, live traffic/connection polling, multi-site connectivity & egress IP orchestration, and Mihomo update progress polling. |
| `webui/src/components/{StatusBarCard,NodesTab,NodeRowCard,ActivityTab,ConnectivityMatrixCard,EgressIpCard,DiagnosticsCard,ConnectionsCard,SubscriptionsTab,SettingsTab,CoreUpdateCard,AdvancedProxyCard,AppRoutingCard,ManagerBottomNav}.tsx` | Shared semantic-token presentation components (Simplified Chinese `zh-CN` UI copy). |
| `module/{module.prop,service.sh,customize.sh,uninstall.sh}`, `out/stage/geodata/` | Module metadata, boot/hot-reload supervisor (`--now`, root cgroup, rotating stderr log, crash rollback), KSU upgrade asset & `webroot/` permissions, bundled `country.mmdb`/`geosite.dat`, and full teardown. |
| `scripts/{build,reload,fetch-mihomo,aarch64-android-linker}.sh`, `mise.toml` | Quality gates, NDK cross-compile, version-cached Mihomo fetch (`out/cache/`), dual-WebUI module zip packaging (`out/sideveil-proxy.zip`), and SSH/ADB hot-reload. |

## 2. Process Topology & Supervision

```mermaid
flowchart TD
    KSU["KernelSU late-start (service.sh / --now)"] -->|"escape to root cgroup + supervisor.pid"| SUP["service.sh supervisor loop"]
    SUP -->|"spawn + rotating stderr log"| DAEMON["sideveil-proxy-daemon (uid 0)"]
    SUP -.->|"on daemon crash: --rollback-only before backoff"| NET["Linux netfilter + ip/ip6 rules (table 2024)"]
    DAEMON -->|"PR_SET_PDEATHSIG(SIGTERM) + pidfd + stderr ring"| MIHOMO["active mihomo (override or bundled)"]
    DAEMON <-->|"HTTP + CSPRNG Bearer token (127.0.0.1:19090)"| MIHOMO
    DAEMON -->|"apply / 3s canary probe / idempotent rollback"| NET
    DAEMON <-->|"NDJSON UDS: UdsClientHello -> RPC & Events"| HUB["sideveild (/data/system/sideveil/run/hub.sock)"]
    HUB <-->|"SideVeil Host Bridge"| DRAWER["SideVeil Drawer WebView (plugin/web/, 344dp native-glass)"]
    KSUWEB["KernelSU Manager WebView (webroot/, standalone)"] -->|"ksuExec: sideveil-proxy-daemon rpc <method> --params-b64 <b64>"| CLI["sideveil-proxy-daemon rpc"]
    CLI <-->|"NDJSON UDS (SO_PEERCRED uid==0, 0600)"| CTRL["local_rpc (/data/adb/sideveil/run/sideveil-proxy.sock)"]
    CTRL <--> DAEMON
```

- **Root Cgroup Isolation**: `service.sh` and `reload.sh` write the supervisor PID into `/sys/fs/cgroup/cgroup.procs` (plus `/dev/cpuctl/cgroup.procs` and `/dev/cpuset/cgroup.procs` when writable) so Android `freezer` and LMK cannot suspend packet forwarding.
- **Deadlock-Free Child Supervision (`mihomo_proc.rs`)**:
  - Installs `PR_SET_PDEATHSIG(SIGTERM)` via `pre_exec` so an abrupt daemon exit terminates Mihomo automatically.
  - Watches process exit via `SYS_pidfd_open` wrapped in Tokio `AsyncFd` (zero polling).
  - Drains child `stderr` continuously in a background task into a bounded ring buffer (64 lines / 8 KiB) so Mihomo can never block on a full 64 KiB pipe; recent lines are attached to startup/crash diagnostics.
- **Serialized Lifecycle & Generation Guard (`controller.rs`, `controller/lifecycle.rs`)**:
  - `ProxyController` holds an async `lifecycle_lock: tokio::sync::Mutex<()>` serializing `setEnabled`, `rollbackNetwork`, config/core reload, subscription-delete stop/reload, core update swap/rollback, and unexpected-exit recovery.
  - Each spawned `ManagedMihomo` is paired with a monotonic `generation: u64`; `on_unexpected_exit(gen)` acquires `lifecycle_lock` and becomes a strict no-op if the slot was already stopped or replaced by a newer healthy process.
  - Failure in `wait_for_mihomo_ready` or `activate_tun_strict` explicitly stops and awaits child termination before returning an error.
- **Minimal Network-Switch Flush (`controller.rs`)**:
  - When SideVeil reports a substantive physical network transition (`NetworkContextSnapshot` transport or active network change), the daemon invokes Mihomo `DELETE /connections` to clear wedged sockets without toggling proxy state.

## 3. Android 16+ Dual-Stack Pure-TUN Routing & Fail-Safe Rollback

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

### Fail-Safe Rollback Matrix (Strict Pure TUN)

| Trigger | Rollback & Recovery Behavior |
| --- | --- |
| `apply_tun_routing` error or 3s `canary_probe(127.0.0.1:<mixed_port>)` failure | Immediate `rollback_tun_routing()` + stop Mihomo child (`managed.stop().await`), clear `enabled`, record `lastError`, emit `STATUS_CHANGED`. No half-broken fallback mode is left active. |
| Unexpected Mihomo exit (`pidfd` readable) | Generation-guarded `rollback_tun_routing()`, clear active process/API slot, record `lastError`, emit `STATUS_CHANGED` + `GROUPS_UPDATED`. |
| User disable, `proxy.rollbackNetwork`, `SIGTERM`/`SIGINT` | `rollback_tun_routing()` (detach/flush/delete IPv4+IPv6 chains -> exact `fwmark`+`table 2024` rule delete -> flush IPv4+IPv6 table 2024 -> 80ms `prohibit 198.18.0.0/15` pulse for stale Fake-IP sockets), then stop Mihomo. |
| Core update hot-restart failure | Restores `mihomo.bak` over `override_bin`, restarts previous healthy Mihomo binary under `lifecycle_lock`, and surfaces error in `CoreUpdateStatusResponse`. |
| Daemon crash under `service.sh` | Supervisor invokes `sideveil-proxy-daemon --rollback-only` before backoff restart. |
| Module removal (`uninstall.sh`) | Stops supervisor pidfile + daemon/mihomo, invokes `--rollback-only`, removes stale `sideveil-proxy.sock`, and runs direct `iptables-legacy`/`ip6tables-legacy` + `ip`/`ip -6` rule/table fallback cleanup. |

## 4. Wire Protocol & Contract Surface

### Hub UDS Framing (`hub_client.rs`)
- Connects to `/data/system/sideveil/run/hub.sock` via `sideveil-plugin-sdk` (`PluginBackendRunner`), authenticates as `sideveil.proxy`, receives inbound JSON-RPC 2.0 calls and `network.contextChanged` host events, and pushes `proxy.statusChanged` / `proxy.groupsUpdated` events.

### Local Privileged Control UDS (`local_rpc.rs`)
- Listens at `/data/adb/sideveil/run/sideveil-proxy.sock` (parent `0700`, socket `0600`) and authenticates every peer via `SO_PEERCRED` (`uid == 0` in production).
- Speaks NDJSON JSON-RPC 2.0 (10 MiB bounded frame reader) dispatched directly into `ProxyController::dispatch_rpc`.
- KernelSU Manager WebUI (`ksuBridge.ts`) invokes `sideveil-proxy-daemon rpc <method> --params-b64 <utf8-base64>` (5s connect timeout, 30s daemon RPC timeout, 12s/35s KSU shell timeout), ensuring shell-safe Unicode parameter passing with zero mock fallback on real devices.

### Mihomo REST Boundary (`mihomo_api.rs`)
- Loopback-only `http://127.0.0.1:19090` authenticated with a per-launch OS CSPRNG Bearer secret (`/dev/urandom`).
- Endpoints: `GET /version`, `PATCH /configs`, `PUT /configs?force=true`, `GET /proxies`, `PUT /proxies/{group}`, `GET /proxies/{node}/delay`, `GET /group/{group}/delay`, `GET /connections`, `DELETE /connections`. Both single-node and group delay treat `delay == 0` as unreachable (`None`).

### JSON-RPC 2.0 Surface (`proxy-core/src/rpc.rs` <-> `webui/src/{types,useProxyRpc}.ts`, 30 Methods + 2 Events)

| Method / Event | Params / Payload | Response | Key Contract Rules |
| --- | --- | --- | --- |
| `proxy.getStatus` | none | `ProxyStatusResponse` | Reports `running`, `coreAvailable`, `coreVersion`, `proxyMode`, `mixedPort`, `autoUpdateHours`, `activeSubscriptionId`, `lastError`. |
| `proxy.setEnabled` | `{ enabled }` | `ProxyStatusResponse` | Serialized via `lifecycle_lock`; strict pure-TUN startup or full rollback stop; emits `STATUS_CHANGED` and `GROUPS_UPDATED`. |
| `proxy.setMode` | `{ mode }` | `ProxyStatusResponse` | Updates persisted mode (`rule`/`global`/`direct`) and live Mihomo via `PATCH /configs`. |
| `proxy.setAutoUpdate` | `{ hours }` | `ProxyStatusResponse` | Default `24` hours; `0` disables scheduled background refresh. |
| `proxy.rollbackNetwork` | none | `ProxyStatusResponse` | Stops core, runs full TUN/netfilter rollback, clears `enabled` and `lastError`. |
| `proxy.getSettings` | none | `ProxySettingsResponse` | Returns `advanced` (`tunStack`, `dnsEnhancedMode`, `sniffEnabled`, `quicMode`, `allowLan`, `mixedPort`, `logLevel`) and `appRouting`. |
| `proxy.updateAdvancedConfig` | `UpdateAdvancedConfigParams` | `ProxySettingsResponse` | Clamps ports/fields, persists atomically, reloads live Mihomo if running. |
| `proxy.setAppRouting` | `{ mode, packages }` | `ProxySettingsResponse` | Sets per-app split-tunnel mode (`off`/`bypass`/`allowlist`) and package list; reloads TUN rules + effective DNS mode. |
| `proxy.toggleAppPackage` | `{ packageName }` | `ProxySettingsResponse` | One-tap foreground app bypass/allowlist toggle used by SideVeil Drawer. |
| `proxy.closeConnections` | none | `CloseConnectionsResponse` | Calls Mihomo `DELETE /connections` to flush active sessions. |
| `proxy.getTraffic` | none | `ProxyTrafficResponse` | Computes live `upBps`, `downBps`, cumulative bytes, and `activeConnections`. |
| `proxy.listConnections` | `{ search?, limit? }` | `ListConnectionsResponse` | Returns filtered active Mihomo connections with chain, host, network, and byte counters. |
| `proxy.runDiagnostics` | none | `DiagnosticsResponse` | Executes 6-item health checklist (`private_dns`, `routing_rule`, `geodata`, `dns_hijack`, `google_204`, `fcm_5228`). |
| `proxy.testConnectivity` | none | `ConnectivityTestResponse` | Runs concurrent 8-target reachability matrix (`cn_direct`, `google`, `github`, `youtube`, `openai`, `claude`, `netflix`, `fcm`). |
| `proxy.checkEgressIp` | none | `EgressIpResponse` | Concurrently probes direct vs. proxy egress IP, country, region/city, and ISP/ASN. |
| `proxy.updateSubscription` | `{ id, name?, url? }` | `SubscriptionRefreshResponse` | Renames and/or updates remote subscription URL, re-validating and refreshing if URL changed. |
| `core.checkUpdate` | `{ channel?, mirrorPrefix?, useProxy? }` | `CoreUpdateInfo` | Queries GitHub Releases (`stable`/`alpha`), locates `android-arm64-v8` asset, compares semver/tag against active/bundled Mihomo. |
| `core.startUpdate` | `{ channel?, downloadUrl?, expectedSha256?, mirrorPrefix?, useProxy? }` | `CoreUpdateStatusResponse` | Starts a single serialized background download/verify/swap task. |
| `core.getUpdateStatus` | none | `CoreUpdateStatusResponse` | Polls update phase (`idle`/`checking`/`downloading`/`verifying`/`installing`/`restarting`/`succeeded`/`failed`), byte progress, `usingOverride`, and `hasBackup`. |
| `core.rollback` | none | `CoreUpdateStatusResponse` | Restores `mihomo.bak` over override binary and hot-restarts Mihomo if running. |
| `core.restoreBundled` | none | `CoreUpdateStatusResponse` | Removes runtime override binary, reverting cleanly to module-bundled `bin/mihomo`. |
| `subscription.list` | none | `SubscriptionListResponse` | Returns redacted summaries (`displayUrl`: `scheme://host[:port]`) and `activeId`. |
| `subscription.import` | `{ name, url?, rawYaml? }` | `SubscriptionImportResponse` | Fetches URL with 8 MiB streaming cap & redirect re-validation, validates YAML, saves atomically. |
| `subscription.refresh` | `{ id }` | `SubscriptionRefreshResponse` | Re-fetches remote URL, updates metadata, reloads Mihomo if active and running. |
| `subscription.select` | `{ id }` | `ProxyStatusResponse` | Clears saved node selections on switch, reloads live core if running, emits status + groups. |
| `subscription.delete` | `{ id }` | `SubscriptionListResponse` | Deletes YAML/metadata; if active while running, reloads next active or stops cleanly and emits `STATUS_CHANGED`. |
| `nodes.list` | none | `NodesListResponse` | `live: boolean` (required). Live from Mihomo when running; static YAML preview when stopped. `Fallback` groups have `selectable: false`. |
| `nodes.select` | `{ group, node }` | `SelectNodeResponse` | Applies to Mihomo when running and persists in `selectedNodes` for replay across restarts. |
| `nodes.testDelay` | `{ node, url?, timeoutMs? }` | `TestDelayResponse` | Validates `http`/`https` probe URL and clamps `timeoutMs` (`500..=15000`). |
| `nodes.testGroupDelay` | `{ group, url?, timeoutMs? }` | `TestGroupDelayResponse` | Same URL validation and timeout clamping; `0` delay normalized to `null`. |
| Event `proxy.statusChanged` | `ProxyStatusResponse` | push | Emitted on every lifecycle, mode, rollback, core swap, and active-subscription transition. |
| Event `proxy.groupsUpdated` | `NodesListResponse` | push | Emitted on start/stop, subscription import/select/refresh/delete, and config reload. |

## 5. State Persistence, YAML Synthesis & Core Override Lifecycle

```mermaid
flowchart LR
    SRC["Remote URL (fetcher.rs, 8 MiB streaming cap) or Raw YAML"] --> PARSE["parse_clash_yaml (subscription.rs)"]
    PARSE --> DISK["subscriptions/<id>.yaml + state.json (tmp -> fsync -> rename)"]
    DISK --> GEN["synthesize_mihomo_config (config_gen.rs)"]
    GEN --> CFG["runtime/config.yaml (pure-TUN hardened invariants)"]
    CFG --> RUN["active mihomo -d runtime -f runtime/config.yaml"]
```

- **Storage Layout (`/data/system/sideveil/data/sideveil.proxy`, mode `0700`, owner `0:0`)**:
  - `state.json`: `PersistedState` (`enabled`, `proxyMode`, `mixedPort`, `autoUpdateHours: 24`, `activeSubscriptionId`, `subscriptions[]`, `selectedNodes`, `advanced`, `appRouting`). Unknown legacy fields (`routingMode`, `smartToggle`) are ignored on load and pruned on re-save.
  - `subscriptions/<id>.yaml`: Raw validated ClashMeta profile (`[a-z0-9_-]` ID check blocks path traversal).
  - `runtime/config.yaml`: Ephemeral synthesized configuration regenerated on every core start or reload.
  - `bin/mihomo` & `bin/mihomo.bak`: Optional runtime Mihomo override and previous-version backup managed by `updater.rs`. `CoreBinaryPaths::active_bin()` resolves `bin/mihomo` when present, falling back to module-bundled `/data/adb/modules/sideveil_proxy/bin/mihomo`.
- **Mihomo Core Update & Rollback Flow (`updater.rs`, `controller/core_update.rs`)**:
  1. `core.checkUpdate` queries GitHub Releases (`MetaCubeX/mihomo`, `stable` or `alpha`) and selects the `android-arm64-v8` `.gz` asset.
  2. `core.startUpdate` downloads `.mihomo.download.gz.tmp` (with live byte counters polled by `core.getUpdateStatus`), verifies optional SHA-256, decompresses `.mihomo.new.tmp`, validates ELF64 AArch64 header and `mihomo -v` execution, rotates existing override to `mihomo.bak`, and renames the staged binary to `bin/mihomo` (`0755`).
  3. If Mihomo is running, the daemon acquires `lifecycle_lock` and restarts the core; on startup/canary failure, it restores `mihomo.bak` and restarts the previous binary automatically.
- **Hardened Synthesis Invariants (`config_gen.rs`)**:

| Synthesized YAML Key | Enforced Value | Rationale |
| --- | --- | --- |
| `allow-lan`, `bind-address` | Configurable `allowLan` (default `false`), `"127.0.0.1"` when disabled | Prevents accidental LAN exposure on untrusted Wi-Fi unless explicitly opted in. |
| `external-controller`, `secret` | `"127.0.0.1:19090"`, OS CSPRNG token | Loopback-only authenticated Mihomo control plane. |
| `ipv6`, `unified-delay`, `tcp-concurrent` | `true`, `true`, `true` | Dual-stack outbound dialing and fast node handshakes. |
| `find-process-mode` | `"off"` | Avoids Android procfs scan overhead and SELinux denials. |
| `routing-mark` | `0x0020_0000` (always enforced) | Loops Mihomo outbound sockets past `SIDEVEIL_PROXY_OUT`. |
| `tun` | `device: sideveil-tun0`, `inet4-address: [172.19.0.1/30]` (kernel assigns `198.18.0.1/30` when `fake-ip-range: 198.18.0.1/16` is active), `inet6-address: [fdfe:dcba:9876::1/126]`, `mtu: 1500`, configurable `stack` (default `mixed`), `auto-route: false`, `dns-hijack: [any:53, tcp://any:53]` | Full dual-stack pure-TUN while daemon retains deterministic routing and rollback control. |
| `dns` | `listen: 127.0.0.1:1053`, `ipv6: true`, `fake-ip-range6: fc00::/18`, `respect-rules: true`, `store-fake-ip`, Android/GMS/FCM/ColorOS `fake-ip-filter`, strips `system` from `default-nameserver`, switches effective mode to `redir-host` + sniffer when app split-tunneling is active | Prevents Android bionic `resolv.conf` failures, DNS leaks, and Fake-IP blackholes across GMS/FCM; preserves subscription `nameserver-policy`. |

## 6. Dual-Surface WebUI Architecture

- **Shared Controller & Typed RPC Core**:
  - `useProxyRpc.ts`: Zero-re-render typed RPC invokers backed by `useTypedPluginClient<ProxyRpcMethodMap, ProxyEventPayloadMap>` (`20s`/`30s` per-method timeouts for delay probes, lifecycle, connectivity, subscription I/O, and core updates).
  - `useProxyController.ts`: Shared state orchestrator coordinating `useProxyNodeActions`, `useProxySubscriptionActions`, `useProxySettingsActions`, `useProxyTelemetry`, `useProxyConnectivityTests`, `useCoreUpdater`, `useProxyDaemonLifecycle`, and `useProxySyncEffects`.
  - `ksuBridge.ts`: Runtime-aware `createProxyBridgeOptions(surface)` factory:
    - `ksu`: routes `plugin.invoke:*` through `sideveil-proxy-daemon rpc <method> --params-b64 <b64>` via `ksuExec` (12s/35s timeout), short-circuits host-only `haptics.trigger`/`ui.toast` with zero subprocess spawn, and never attaches mock handlers.
    - `host`: uses `SideVeilPluginProvider` origin-checked native bridge (`resolvePluginOrigin(PROXY_PLUGIN_MANIFEST.id)`), with zero mock fallback.
    - `mock` / `browser`: attaches `createMockProxyHandlers()` covering all 30 RPC methods for local Vite preview.
- **Surface 1 — SideVeil Drawer (`ProxyPluginApp.tsx` -> `out/stage/plugin/web/`)**:
  - `ThemeProvider` (`frosted-glass`, `native-glass`, `344dp`) with `useSyncedTheme()`.
  - Focuses strictly on fast overlay actions: `StatusBarCard` (master toggle, live speed, proxy mode, foreground app split-tunnel toggle, connection flush) + `NodesTab` (group selector, delay sort, node switching, delay test) + footer hint directing heavy workflows to KernelSU Manager.
- **Surface 2 — KernelSU Manager (`ProxyManagerApp.tsx` -> `out/stage/webroot/`)**:
  - `ThemeProvider` (`frosted-glass`, `standalone`, `max-w-2xl`) with offline daemon `StatusBanner` (one-tap detached `nohup /system/bin/sh .../service.sh --now >/dev/null 2>&1 </dev/null &` + readiness poll) and 4-tab `ManagerBottomNav`:
    - `nodes`: `StatusBarCard` + `NodesTab`
    - `activity` (Test Center): `ConnectivityMatrixCard` (8-site matrix), `EgressIpCard` (direct vs. proxy IP), `DiagnosticsCard` (6-item checklist with quick fixes), `ConnectionsCard`
    - `subscriptions`: `SubscriptionsTab` (import URL/YAML, edit/rename, refresh, select, delete, auto-update cadence)
    - `settings`: `CoreUpdateCard` (Mihomo channel selector, check/download progress, rollback, restore bundled), `AdvancedProxyCard` (TUN stack, DNS mode, sniffer, QUIC, LAN, port, log level), `AppRoutingCard`, emergency network rollback.
- **Quality Constraints**: Semantic CSS tokens only; Simplified Chinese (`zh-CN`) user-facing copy; `aria-label` on interactive controls; zero direct `window.__GOJONA_HOST__` / `window.__POCHITA_HOST__` / `window.ksu` / `window.postMessage` access; `<= 300` lines per authored source/test file (`400` hard limit checked by `webui/test/standards.test.mjs`).

## 7. Verification & Hot-Reload Workflows

```bash
# 1. Full quality gate (version:check, contracts:check, daemon:check, webui:check)
mise run check

# 2. Build flashable KernelSU zip (runs daemon:check, NDK build, Mihomo fetch, webui check)
bash scripts/build.sh

# 3. Hot-reload onto an active Android device (SSH, ADB serial, or on-device local)
bash scripts/reload.sh --ssh <host> [--webui-only | --daemon-only] [--skip-build]
bash scripts/reload.sh --adb <serial> [--webui-only | --daemon-only] [--skip-build]
```

- **Quality Gate (`mise run check`)**:
  - `mise run version:check` + `mise run contracts:check`: verifies contract/code/schema parity and version alignment across `module.prop`, `Cargo.toml`, `package.json`, and manifests.
  - `mise run daemon:check`: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
  - `mise run webui:check`: `pnpm lint` (Biome), `pnpm typecheck` (`tsc --noEmit`), `pnpm build` (Vite -> `out/stage/plugin/web/` + `out/stage/webroot/`), `pnpm test` (`node --test`).
- **KernelSU Packaging (`bash scripts/build.sh` / `mise run build`)**: Runs `daemon:check`, cross-compiles `sideveil-proxy-daemon` for `aarch64-linux-android`, fetches version-pinned `out/stage/bin/mihomo` (`out/cache/mihomo-${MIHOMO_VERSION}-android-arm64-v8`), runs `pnpm check`, validates both `plugin/web/index.html` and `webroot/index.html`, and packages `out/sideveil-proxy.zip`.
- **On-Device Hot-Reload (`bash scripts/reload.sh`)**: Supports `--ssh <target>`, `--adb <serial>` (isolated SSH forward with `su` fallback), and `--local`, plus `--webui-only`, `--daemon-only`, and `--skip-build`; syncs both `plugin/web/` and `webroot/` in `full`/`webui` modes, uses `mise exec --` for local builds when available, and restarts `service.sh --now` inside the root cgroup.
