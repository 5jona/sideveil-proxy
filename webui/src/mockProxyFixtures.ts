/**
 * Synthetic proxy nodes, strategy groups, settings, and subscription fixtures
 * for browser preview and contract tests.
 */

import { sanitizePackageList } from './appRoutingHelpers.ts';
import {
  PROXY_DEFAULTS,
  type ProxyGroupView,
  type ProxyNodeView,
  type ProxySettingsResponse,
  type ProxyStatusResponse,
  type SubscriptionSummary,
  type UpdateAdvancedConfigParams,
  type UpdateSmartToggleParams,
} from './types.ts';

export const BASE_NODES: readonly ProxyNodeView[] = [
  { name: '东京 IEPL-01', protocol: 'VLESS', delayMs: 46, alive: true },
  { name: '香港 BGP-02', protocol: 'Hysteria2', delayMs: 38, alive: true },
  { name: '新加坡 CN2-01', protocol: 'Trojan', delayMs: 185, alive: true },
  { name: '圣何塞直连-01', protocol: 'Shadowsocks', delayMs: 390, alive: true },
];

export function createInitialMockStatus(): ProxyStatusResponse {
  return {
    running: true,
    coreAvailable: true,
    coreVersion: 'mihomo-1.19.3-alpha (android-arm64)',
    proxyMode: 'rule',
    routingMode: 'tun',
    activeSubscriptionId: 'sub-demo-a',
    fallbackActive: false,
    mixedPort: PROXY_DEFAULTS.DEFAULT_MIXED_PORT,
    autoUpdateHours: PROXY_DEFAULTS.DEFAULT_AUTO_UPDATE_HOURS,
  };
}

export function createInitialMockSubscriptions(now: number): SubscriptionSummary[] {
  return [
    {
      id: 'sub-demo-a',
      name: '示例线路 A',
      displayUrl: 'https://sub.example.invalid',
      hasRemoteUrl: true,
      nodeCount: 5,
      groupCount: 4,
      updatedAtMs: now - 1_800_000,
      userInfo: {
        uploadBytes: 4_294_967_296,
        downloadBytes: 27_917_287_424,
        totalBytes: 107_374_182_400,
        expireEpochSecs: 1893456000,
      },
    },
    {
      id: 'sub-backup-b',
      name: '备用配置 B',
      displayUrl: 'https://backup.example.invalid',
      hasRemoteUrl: true,
      nodeCount: 3,
      groupCount: 2,
      updatedAtMs: now - 86_400_000,
      userInfo: {
        uploadBytes: 1_073_741_824,
        downloadBytes: 5_368_709_120,
        totalBytes: 53_687_091_200,
        expireEpochSecs: 1861920000,
      },
    },
  ];
}

export function createInitialMockGroups(): ProxyGroupView[] {
  return [
    {
      name: '节点选择',
      groupType: 'Selector',
      selected: '东京 IEPL-01',
      selectable: true,
      nodes: [
        { name: '自动选择', protocol: 'URLTest', delayMs: 38, alive: true },
        ...BASE_NODES.map((n) => ({ ...n })),
      ],
    },
    {
      name: '自动选择',
      groupType: 'URLTest',
      selected: '香港 BGP-02',
      selectable: false,
      nodes: BASE_NODES.map((n) => ({ ...n })),
    },
    {
      name: '流媒体',
      groupType: 'Selector',
      selected: '香港 BGP-02',
      selectable: true,
      nodes: [
        { name: '节点选择', protocol: 'Selector', delayMs: 46, alive: true },
        ...BASE_NODES.slice(0, 3).map((n) => ({ ...n })),
      ],
    },
    {
      name: 'GLOBAL',
      groupType: 'Selector',
      selected: '节点选择',
      selectable: true,
      nodes: [
        { name: '节点选择', protocol: 'Selector', delayMs: 46, alive: true },
        ...BASE_NODES.map((n) => ({ ...n })),
      ],
    },
  ];
}

export function cloneGroups(groups: ProxyGroupView[]): ProxyGroupView[] {
  return groups.map((g) => ({ ...g, nodes: g.nodes.map((n) => ({ ...n })) }));
}

export function cloneSubscription(item: SubscriptionSummary): SubscriptionSummary {
  return {
    id: item.id,
    name: item.name,
    hasRemoteUrl: item.hasRemoteUrl,
    nodeCount: item.nodeCount,
    groupCount: item.groupCount,
    updatedAtMs: item.updatedAtMs,
    ...(item.displayUrl !== undefined ? { displayUrl: item.displayUrl } : {}),
    ...(item.userInfo !== undefined ? { userInfo: { ...item.userInfo } } : {}),
    ...(item.lastError !== undefined ? { lastError: item.lastError } : {}),
  };
}

export function cloneStatus(status: ProxyStatusResponse): ProxyStatusResponse {
  return {
    running: status.running,
    coreAvailable: status.coreAvailable,
    proxyMode: status.proxyMode,
    routingMode: status.routingMode,
    fallbackActive: status.fallbackActive,
    mixedPort: status.mixedPort,
    autoUpdateHours: status.autoUpdateHours,
    ...(status.coreVersion !== undefined ? { coreVersion: status.coreVersion } : {}),
    ...(status.activeSubscriptionId !== undefined
      ? { activeSubscriptionId: status.activeSubscriptionId }
      : {}),
    ...(status.lastError !== undefined ? { lastError: status.lastError } : {}),
  };
}

export function redactDisplayUrl(rawUrl?: string): string | undefined {
  if (!rawUrl || typeof rawUrl !== 'string') return undefined;
  try {
    const parsed = new URL(rawUrl.trim());
    return `${parsed.protocol}//${parsed.host}`;
  } catch {
    return 'https://sub.example.invalid';
  }
}

export function syntheticDelayForNode(name: string, tick: number): number {
  let hash = tick * 17;
  for (let i = 0; i < name.length; i += 1) hash = (hash * 31 + name.charCodeAt(i)) % 997;
  if (name.includes('圣何塞')) return 360 + (hash % 70);
  if (name.includes('新加坡')) return 165 + (hash % 60);
  return 32 + (hash % 55);
}

export function createInitialMockSettings(): ProxySettingsResponse {
  return {
    advanced: {
      ipv6: true,
      tunStack: 'mixed',
      unifiedDelay: true,
      tcpConcurrent: true,
      dnsEnhancedMode: 'fake-ip',
      sniffEnabled: true,
      allowLan: false,
      logLevel: 'warning',
      mixedPort: PROXY_DEFAULTS.DEFAULT_MIXED_PORT,
      quicMode: 'reject',
    },
    smartToggle: {
      enabled: false,
      trustedSsids: ['HomeWifi-5G'],
      probeOpenclash: true,
      openclashPort: PROXY_DEFAULTS.DEFAULT_OPENCLASH_PORT,
      autoDisableOnLan: true,
      autoEnableOutsideLan: true,
    },
    smartState: {
      environment: 'external',
      currentSsid: 'Cafe-Guest',
      autoPaused: false,
      reason: 'External network detected',
    },
    appRouting: {
      mode: 'off',
      packages: [],
    },
  };
}

export function cloneSettings(settings: ProxySettingsResponse): ProxySettingsResponse {
  return {
    advanced: { ...settings.advanced },
    smartToggle: {
      ...settings.smartToggle,
      trustedSsids: [...settings.smartToggle.trustedSsids],
    },
    smartState: {
      environment: settings.smartState.environment,
      autoPaused: settings.smartState.autoPaused,
      ...(settings.smartState.currentSsid !== undefined
        ? { currentSsid: settings.smartState.currentSsid }
        : {}),
      ...(settings.smartState.reason !== undefined ? { reason: settings.smartState.reason } : {}),
    },
    appRouting: {
      mode: settings.appRouting.mode,
      packages: [...settings.appRouting.packages],
    },
  };
}

export function applyMockAdvancedConfig(
  settings: ProxySettingsResponse,
  patch: UpdateAdvancedConfigParams | undefined,
): void {
  if (!patch) return;
  if (typeof patch.ipv6 === 'boolean') settings.advanced.ipv6 = patch.ipv6;
  if (patch.tunStack) settings.advanced.tunStack = patch.tunStack;
  if (patch.quicMode) settings.advanced.quicMode = patch.quicMode;
  if (typeof patch.unifiedDelay === 'boolean') settings.advanced.unifiedDelay = patch.unifiedDelay;
  if (typeof patch.tcpConcurrent === 'boolean') {
    settings.advanced.tcpConcurrent = patch.tcpConcurrent;
  }
  if (patch.dnsEnhancedMode) settings.advanced.dnsEnhancedMode = patch.dnsEnhancedMode;
  if (typeof patch.sniffEnabled === 'boolean') settings.advanced.sniffEnabled = patch.sniffEnabled;
  if (typeof patch.allowLan === 'boolean') settings.advanced.allowLan = patch.allowLan;
  if (patch.logLevel) settings.advanced.logLevel = patch.logLevel;
  if (typeof patch.mixedPort === 'number' && Number.isFinite(patch.mixedPort)) {
    const port = Math.round(patch.mixedPort);
    settings.advanced.mixedPort =
      port === 0 ? PROXY_DEFAULTS.DEFAULT_MIXED_PORT : Math.min(65535, Math.max(1024, port));
  }
}

export function applyMockSmartToggle(
  settings: ProxySettingsResponse,
  patch: UpdateSmartToggleParams | undefined,
): void {
  if (!patch) return;
  if (typeof patch.enabled === 'boolean') settings.smartToggle.enabled = patch.enabled;
  if (Array.isArray(patch.trustedSsids)) {
    settings.smartToggle.trustedSsids = sanitizePackageList(patch.trustedSsids);
  }
  if (typeof patch.probeOpenclash === 'boolean') {
    settings.smartToggle.probeOpenclash = patch.probeOpenclash;
  }
  if (typeof patch.openclashPort === 'number' && Number.isFinite(patch.openclashPort)) {
    const port = Math.round(patch.openclashPort);
    settings.smartToggle.openclashPort =
      port < 1 ? PROXY_DEFAULTS.DEFAULT_OPENCLASH_PORT : Math.min(65535, port);
  }
  if (typeof patch.autoDisableOnLan === 'boolean') {
    settings.smartToggle.autoDisableOnLan = patch.autoDisableOnLan;
  }
  if (typeof patch.autoEnableOutsideLan === 'boolean') {
    settings.smartToggle.autoEnableOutsideLan = patch.autoEnableOutsideLan;
  }
}
