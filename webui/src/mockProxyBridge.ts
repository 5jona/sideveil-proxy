import type { MockRpcHandler } from '@pochita/bridge';
import {
  type NodesListResponse,
  type ProxyGroupView,
  type ProxyMode,
  type ProxyNodeView,
  type ProxyStatusResponse,
  type RoutingMode,
  RPC_METHODS,
  type SelectNodeResponse,
  type SubscriptionImportResponse,
  type SubscriptionListResponse,
  type SubscriptionRefreshResponse,
  type SubscriptionSummary,
  type TestDelayResponse,
  type TestGroupDelayResponse,
} from './types.ts';

function cloneGroups(groups: ProxyGroupView[]): ProxyGroupView[] {
  return groups.map((g) => ({ ...g, nodes: g.nodes.map((n) => ({ ...n })) }));
}

function cloneSubscriptions(items: SubscriptionSummary[]): SubscriptionSummary[] {
  return items.map((s) => ({ ...s, userInfo: s.userInfo ? { ...s.userInfo } : null }));
}

function redactDisplayUrl(rawUrl?: string | null): string | null {
  if (!rawUrl || typeof rawUrl !== 'string') return null;
  try {
    const parsed = new URL(rawUrl.trim());
    return `${parsed.protocol}//${parsed.host}`;
  } catch {
    return 'https://sub.example.invalid';
  }
}

function syntheticDelayForNode(name: string, tick: number): number {
  let hash = tick * 17;
  for (let i = 0; i < name.length; i += 1) hash = (hash * 31 + name.charCodeAt(i)) % 997;
  if (name.includes('圣何塞')) return 360 + (hash % 70);
  if (name.includes('新加坡')) return 165 + (hash % 60);
  return 32 + (hash % 55);
}

const BASE_NODES: ProxyNodeView[] = [
  { name: '东京 IEPL-01', protocol: 'VLESS', delayMs: 46, alive: true },
  { name: '香港 BGP-02', protocol: 'Hysteria2', delayMs: 38, alive: true },
  { name: '新加坡 CN2-01', protocol: 'Trojan', delayMs: 185, alive: true },
  { name: '圣何塞直连-01', protocol: 'Shadowsocks', delayMs: 390, alive: true },
];

export interface MockProxyHandlers {
  onMockRpc: MockRpcHandler;
  onMockPluginInvoke: (method: string, params?: unknown) => unknown;
  invoke: (method: string, params?: unknown) => unknown;
}

export function createMockProxyHandlers(): MockProxyHandlers {
  const now = Date.now();
  let subSeq = 3;
  let probeTick = 1;
  let groupsUpdatedAtMs = now;

  const status: ProxyStatusResponse = {
    running: true,
    coreAvailable: true,
    coreVersion: 'mihomo-1.19.3-alpha (android-arm64)',
    proxyMode: 'rule',
    routingMode: 'tun',
    activeSubscriptionId: 'sub-demo-a',
    lastError: null,
    fallbackActive: false,
    mixedPort: 7890,
    autoUpdateHours: 12,
  };

  let subscriptions: SubscriptionSummary[] = [
    {
      id: 'sub-demo-a',
      name: '示例线路 A',
      displayUrl: 'https://sub.example.invalid',
      hasRemoteUrl: true,
      nodeCount: 5,
      groupCount: 3,
      updatedAtMs: now - 1_800_000,
      userInfo: {
        uploadBytes: 4_294_967_296,
        downloadBytes: 27_917_287_424,
        totalBytes: 107_374_182_400,
        expireEpochSecs: 1893456000,
      },
      lastError: null,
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
      lastError: null,
    },
  ];

  const groups: ProxyGroupView[] = [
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
  ];

  const applyNodeDelay = (nodeName: string, delayMs: number): void => {
    for (const group of groups) {
      for (const item of group.nodes) {
        if (item.name === nodeName) {
          item.delayMs = delayMs;
          item.alive = true;
        }
      }
    }
    groupsUpdatedAtMs = Date.now();
  };

  const onMockPluginInvoke = (method: string, params?: unknown): unknown => {
    const obj = params && typeof params === 'object' ? (params as Record<string, unknown>) : {};

    switch (method) {
      case RPC_METHODS.PROXY_GET_STATUS:
        return { ...status };

      case RPC_METHODS.PROXY_SET_ENABLED: {
        if (typeof obj.enabled === 'boolean') {
          if (obj.enabled && status.activeSubscriptionId === null) {
            throw new Error('请先导入并启用订阅后再启动代理');
          }
          status.running = obj.enabled;
          if (obj.enabled) {
            status.fallbackActive = false;
            status.lastError = null;
          }
        }
        return { ...status };
      }

      case RPC_METHODS.PROXY_SET_MODE: {
        const mode = obj.mode as ProxyMode | undefined;
        if (mode === 'rule' || mode === 'global' || mode === 'direct') {
          status.proxyMode = mode;
        }
        return { ...status };
      }

      case RPC_METHODS.PROXY_SET_ROUTING_MODE: {
        const routingMode = obj.routingMode as RoutingMode | undefined;
        if (routingMode === 'tun' || routingMode === 'local') {
          status.routingMode = routingMode;
          if (routingMode === 'local') status.fallbackActive = false;
        }
        return { ...status };
      }

      case RPC_METHODS.PROXY_SET_AUTO_UPDATE: {
        if (typeof obj.hours === 'number' && Number.isFinite(obj.hours) && obj.hours >= 0) {
          status.autoUpdateHours = Math.round(obj.hours);
        }
        return { ...status };
      }

      case RPC_METHODS.PROXY_ROLLBACK_NETWORK: {
        status.running = false;
        status.fallbackActive = false;
        status.lastError = null;
        return { ...status };
      }

      case RPC_METHODS.SUBSCRIPTION_LIST:
        return {
          subscriptions: cloneSubscriptions(subscriptions),
          activeId: status.activeSubscriptionId,
        } satisfies SubscriptionListResponse;

      case RPC_METHODS.SUBSCRIPTION_IMPORT: {
        const rawName = typeof obj.name === 'string' ? obj.name.trim() : '';
        const rawUrl = typeof obj.url === 'string' ? obj.url.trim() : '';
        const rawYaml = typeof obj.rawYaml === 'string' ? obj.rawYaml.trim() : '';
        if (!rawName) throw new Error('订阅名称不能为空');
        if (!rawUrl && !rawYaml) throw new Error('请提供订阅链接或 YAML 内容');
        const id = `sub-mock-${subSeq++}`;
        const hasRemoteUrl = rawUrl.length > 0;
        const created: SubscriptionSummary = {
          id,
          name: rawName,
          displayUrl: hasRemoteUrl ? redactDisplayUrl(rawUrl) : null,
          hasRemoteUrl,
          nodeCount: 5,
          groupCount: 3,
          updatedAtMs: Date.now(),
          userInfo: hasRemoteUrl
            ? {
                uploadBytes: 536_870_912,
                downloadBytes: 2_147_483_648,
                totalBytes: 107_374_182_400,
                expireEpochSecs: 1893456000,
              }
            : null,
          lastError: null,
        };
        subscriptions = [...subscriptions, created];
        status.activeSubscriptionId = created.id;
        return {
          subscription: { ...created },
          activeId: status.activeSubscriptionId,
        } satisfies SubscriptionImportResponse;
      }

      case RPC_METHODS.SUBSCRIPTION_REFRESH: {
        const id = typeof obj.id === 'string' ? obj.id : '';
        const target = subscriptions.find((item) => item.id === id);
        if (!target) throw new Error(`未找到订阅: ${id}`);
        target.updatedAtMs = Date.now();
        target.lastError = null;
        return {
          subscription: { ...target, userInfo: target.userInfo ? { ...target.userInfo } : null },
        } satisfies SubscriptionRefreshResponse;
      }

      case RPC_METHODS.SUBSCRIPTION_SELECT: {
        const id = typeof obj.id === 'string' ? obj.id : '';
        const target = subscriptions.find((item) => item.id === id);
        if (!target) throw new Error(`未找到订阅: ${id}`);
        status.activeSubscriptionId = target.id;
        return {
          subscriptions: cloneSubscriptions(subscriptions),
          activeId: status.activeSubscriptionId,
        } satisfies SubscriptionListResponse;
      }

      case RPC_METHODS.SUBSCRIPTION_DELETE: {
        const id = typeof obj.id === 'string' ? obj.id : '';
        subscriptions = subscriptions.filter((item) => item.id !== id);
        if (status.activeSubscriptionId === id) {
          status.activeSubscriptionId = subscriptions[0]?.id ?? null;
          if (status.activeSubscriptionId === null) {
            status.running = false;
          }
        }
        return {
          subscriptions: cloneSubscriptions(subscriptions),
          activeId: status.activeSubscriptionId,
        } satisfies SubscriptionListResponse;
      }

      case RPC_METHODS.NODES_LIST: {
        if (status.activeSubscriptionId === null) {
          return {
            groups: [],
            live: false,
            updatedAtMs: groupsUpdatedAtMs,
          } satisfies NodesListResponse;
        }
        const listedGroups = status.running
          ? cloneGroups(groups)
          : groups.map((group) => ({
              ...group,
              nodes: group.nodes.map((node) => ({ ...node, delayMs: null, alive: true })),
            }));
        return {
          groups: listedGroups,
          live: status.running,
          updatedAtMs: groupsUpdatedAtMs,
        } satisfies NodesListResponse;
      }

      case RPC_METHODS.NODES_SELECT: {
        if (status.activeSubscriptionId === null) {
          throw new Error('请先导入并启用订阅');
        }
        const groupName = typeof obj.group === 'string' ? obj.group : '';
        const nodeName = typeof obj.node === 'string' ? obj.node : '';
        const targetGroup = groups.find((item) => item.name === groupName);
        if (!targetGroup) throw new Error(`未找到策略组: ${groupName}`);
        if (!targetGroup.selectable) throw new Error(`策略组 ${groupName} 不支持手动切换节点`);
        const targetNode = targetGroup.nodes.find((item) => item.name === nodeName);
        if (!targetNode) throw new Error(`策略组 ${groupName} 中不存在节点 ${nodeName}`);
        targetGroup.selected = targetNode.name;
        groupsUpdatedAtMs = Date.now();
        return {
          group: targetGroup.name,
          selected: targetGroup.selected,
        } satisfies SelectNodeResponse;
      }

      case RPC_METHODS.NODES_TEST_DELAY: {
        if (!status.running) throw new Error('代理尚未启动，请先启动代理后再测速');
        const nodeName = typeof obj.node === 'string' ? obj.node : '';
        probeTick += 1;
        const delayMs = syntheticDelayForNode(nodeName, probeTick);
        applyNodeDelay(nodeName, delayMs);
        return { node: nodeName, delayMs, error: null } satisfies TestDelayResponse;
      }

      case RPC_METHODS.NODES_TEST_GROUP_DELAY: {
        if (!status.running) throw new Error('代理尚未启动，请先启动代理后再测速');
        const groupName = typeof obj.group === 'string' ? obj.group : '';
        const targetGroup = groups.find((item) => item.name === groupName);
        if (!targetGroup) throw new Error(`未找到策略组: ${groupName}`);
        probeTick += 1;
        const delays: Record<string, number | null> = {};
        let bestNode = targetGroup.selected;
        let bestDelay = Number.POSITIVE_INFINITY;
        for (const node of targetGroup.nodes) {
          const delayMs = syntheticDelayForNode(node.name, probeTick);
          delays[node.name] = delayMs;
          applyNodeDelay(node.name, delayMs);
          if (delayMs < bestDelay) {
            bestDelay = delayMs;
            bestNode = node.name;
          }
        }
        if (targetGroup.groupType === 'URLTest' && bestNode) {
          targetGroup.selected = bestNode;
        }
        return { group: targetGroup.name, delays } satisfies TestGroupDelayResponse;
      }

      default:
        throw new Error(`Unsupported mock RPC method: ${method}`);
    }
  };

  const onMockRpc: MockRpcHandler = (method, params) => {
    if (method === 'config.get') {
      return { themeId: 'coloros-glass', colorMode: 'system', surfaceMode: 'native-glass' };
    }
    if (method === 'haptics.trigger') return { ok: true };
    return onMockPluginInvoke(method, params);
  };

  return { onMockRpc, onMockPluginInvoke, invoke: onMockPluginInvoke };
}
