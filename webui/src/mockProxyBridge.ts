/**
 * Browser preview mock JSON-RPC 2.0 handler implementing all 26 SideVeil Proxy methods.
 */

import type { MockRpcHandler } from '@gojona/bridge';
import { applyToggleAppPackage, sanitizePackageList } from './appRoutingHelpers.ts';
import {
  applyMockAdvancedConfig,
  applyMockSmartToggle,
  cloneGroups,
  cloneSettings,
  cloneStatus,
  cloneSubscription,
  createInitialMockGroups,
  createInitialMockSettings,
  createInitialMockStatus,
  createInitialMockSubscriptions,
  redactDisplayUrl,
  syntheticDelayForNode,
} from './mockProxyFixtures.ts';
import {
  buildMockDiagnostics,
  buildMockTraffic,
  createInitialMockConnections,
  filterMockConnections,
} from './mockProxyTelemetry.ts';
import {
  APP_ROUTING_MODE_VALUES,
  PROXY_METHODS,
  type ProxyRpcMethodMap,
  type SubscriptionSummary,
} from './types.ts';

type ProxyRpcHandlers = {
  [M in keyof ProxyRpcMethodMap]: (
    params: ProxyRpcMethodMap[M]['params'],
  ) => ProxyRpcMethodMap[M]['result'];
};

export interface MockProxyHandlers {
  onMockRpc: MockRpcHandler;
  onMockPluginInvoke: (method: string, params?: unknown) => unknown;
  invoke: (method: string, params?: unknown) => unknown;
}

export function createMockProxyHandlers(): MockProxyHandlers {
  const now = Date.now();
  let subSeq = 3;
  let probeTick = 1;
  let trafficTick = 1;
  let groupsUpdatedAtMs = now;

  const status = createInitialMockStatus();
  const settings = createInitialMockSettings();
  let subscriptions = createInitialMockSubscriptions(now);
  const groups = createInitialMockGroups();
  let connections = createInitialMockConnections();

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

  const buildSubList = () => ({
    subscriptions: subscriptions.map(cloneSubscription),
    ...(status.activeSubscriptionId !== undefined ? { activeId: status.activeSubscriptionId } : {}),
  });

  const handlers: ProxyRpcHandlers = {
    [PROXY_METHODS.PROXY_GET_STATUS]: () => cloneStatus(status),

    [PROXY_METHODS.PROXY_SET_ENABLED]: (p) => {
      if (typeof p?.enabled === 'boolean') {
        if (p.enabled && status.activeSubscriptionId == null) {
          throw new Error('请先导入并启用订阅后再启动代理');
        }
        status.running = p.enabled;
        if (p.enabled) {
          status.fallbackActive = false;
          delete status.lastError;
          if (connections.length === 0) connections = createInitialMockConnections();
        }
      }
      return cloneStatus(status);
    },

    [PROXY_METHODS.PROXY_SET_MODE]: (p) => {
      if (p?.mode === 'rule' || p?.mode === 'global' || p?.mode === 'direct') {
        status.proxyMode = p.mode;
      }
      return cloneStatus(status);
    },

    [PROXY_METHODS.PROXY_SET_ROUTING_MODE]: (p) => {
      if (p?.routingMode === 'tun' || p?.routingMode === 'local') {
        status.routingMode = p.routingMode;
        if (p.routingMode === 'local') status.fallbackActive = false;
      }
      return cloneStatus(status);
    },

    [PROXY_METHODS.PROXY_SET_AUTO_UPDATE]: (p) => {
      if (typeof p?.hours === 'number' && Number.isFinite(p.hours) && p.hours >= 0) {
        status.autoUpdateHours = Math.round(p.hours);
      }
      return cloneStatus(status);
    },

    [PROXY_METHODS.PROXY_ROLLBACK_NETWORK]: () => {
      status.running = false;
      status.fallbackActive = false;
      delete status.lastError;
      return cloneStatus(status);
    },

    [PROXY_METHODS.PROXY_GET_SETTINGS]: () => cloneSettings(settings),

    [PROXY_METHODS.PROXY_UPDATE_ADVANCED_CONFIG]: (p) => {
      applyMockAdvancedConfig(settings, p);
      status.mixedPort = settings.advanced.mixedPort;
      return cloneSettings(settings);
    },

    [PROXY_METHODS.PROXY_UPDATE_SMART_TOGGLE]: (p) => {
      applyMockSmartToggle(settings, p);
      return cloneSettings(settings);
    },

    [PROXY_METHODS.PROXY_EVALUATE_SMART_TOGGLE]: () => {
      const ssid = settings.smartState.currentSsid;
      const isTrusted = ssid != null && settings.smartToggle.trustedSsids.includes(ssid);
      if (isTrusted) {
        settings.smartState.environment = 'trusted_wifi';
        settings.smartState.reason = `Trusted Wi-Fi matched (${ssid})`;
        if (
          settings.smartToggle.enabled &&
          settings.smartToggle.autoDisableOnLan &&
          status.running
        ) {
          status.running = false;
          settings.smartState.autoPaused = true;
        }
      } else {
        settings.smartState.environment = 'external';
        settings.smartState.reason = 'External network detected';
        if (
          settings.smartToggle.enabled &&
          settings.smartToggle.autoEnableOutsideLan &&
          settings.smartState.autoPaused
        ) {
          status.running = true;
          settings.smartState.autoPaused = false;
        }
      }
      return cloneSettings(settings);
    },

    [PROXY_METHODS.PROXY_SET_APP_ROUTING]: (p) => {
      if (p?.mode && APP_ROUTING_MODE_VALUES.includes(p.mode)) {
        settings.appRouting.mode = p.mode;
      }
      if (Array.isArray(p?.packages)) {
        settings.appRouting.packages = sanitizePackageList(p.packages);
      }
      return cloneSettings(settings);
    },

    [PROXY_METHODS.PROXY_TOGGLE_APP_PACKAGE]: (p) => {
      const pkg = typeof p?.packageName === 'string' ? p.packageName.trim() : '';
      if (!pkg || /\s/.test(pkg)) {
        throw new Error('valid Android packageName is required');
      }
      settings.appRouting = applyToggleAppPackage(settings.appRouting, pkg, p?.routed);
      return cloneSettings(settings);
    },

    [PROXY_METHODS.PROXY_CLOSE_CONNECTIONS]: () => {
      connections = [];
      return { closed: true };
    },

    [PROXY_METHODS.PROXY_GET_TRAFFIC]: () => {
      trafficTick += 1;
      return buildMockTraffic(status.running, connections.length, trafficTick);
    },

    [PROXY_METHODS.PROXY_LIST_CONNECTIONS]: (p) =>
      filterMockConnections(connections, status.running, p),

    [PROXY_METHODS.PROXY_RUN_DIAGNOSTICS]: () =>
      buildMockDiagnostics(status.running, status.routingMode, settings.advanced.ipv6),

    [PROXY_METHODS.PROXY_UPDATE_SUBSCRIPTION]: (p) => {
      const id = typeof p?.id === 'string' ? p.id : '';
      const target = subscriptions.find((item) => item.id === id);
      if (!target) throw new Error('subscription not found');
      const newName = typeof p?.name === 'string' ? p.name.trim() : undefined;
      const newUrl = typeof p?.url === 'string' ? p.url.trim() : undefined;
      if (newName !== undefined && !newName) throw new Error('subscription name cannot be empty');
      if (newUrl !== undefined && !newUrl) throw new Error('subscription URL cannot be empty');
      if (newName === undefined && newUrl === undefined) {
        throw new Error('at least one of name or url must be provided');
      }
      if (newName !== undefined) target.name = newName;
      if (newUrl !== undefined) {
        target.hasRemoteUrl = true;
        target.displayUrl = redactDisplayUrl(newUrl) ?? target.displayUrl;
        delete target.lastError;
      }
      target.updatedAtMs = Date.now();
      return { subscription: cloneSubscription(target) };
    },

    [PROXY_METHODS.SUBSCRIPTION_LIST]: () => buildSubList(),

    [PROXY_METHODS.SUBSCRIPTION_IMPORT]: (p) => {
      const rawName = typeof p?.name === 'string' ? p.name.trim() : '';
      const rawUrl = typeof p?.url === 'string' ? p.url.trim() : '';
      const rawYaml = typeof p?.rawYaml === 'string' ? p.rawYaml.trim() : '';
      if (!rawName) throw new Error('订阅名称不能为空');
      if (!rawUrl && !rawYaml) throw new Error('请提供订阅链接或 YAML 内容');
      const id = `sub-mock-${subSeq++}`;
      const hasRemoteUrl = rawUrl.length > 0;
      const displayUrl = hasRemoteUrl ? redactDisplayUrl(rawUrl) : undefined;
      const created: SubscriptionSummary = {
        id,
        name: rawName,
        hasRemoteUrl,
        nodeCount: 5,
        groupCount: 4,
        updatedAtMs: Date.now(),
        ...(displayUrl !== undefined ? { displayUrl } : {}),
        ...(hasRemoteUrl
          ? {
              userInfo: {
                uploadBytes: 536_870_912,
                downloadBytes: 2_147_483_648,
                totalBytes: 107_374_182_400,
                expireEpochSecs: 1893456000,
              },
            }
          : {}),
      };
      subscriptions = [...subscriptions, created];
      if (p?.activate !== false) {
        status.activeSubscriptionId = created.id;
      }
      return {
        subscription: cloneSubscription(created),
        ...(status.activeSubscriptionId !== undefined
          ? { activeId: status.activeSubscriptionId }
          : {}),
      };
    },

    [PROXY_METHODS.SUBSCRIPTION_REFRESH]: (p) => {
      const id = typeof p?.id === 'string' ? p.id : '';
      const target = subscriptions.find((item) => item.id === id);
      if (!target) throw new Error(`未找到订阅: ${id}`);
      target.updatedAtMs = Date.now();
      delete target.lastError;
      return { subscription: cloneSubscription(target) };
    },

    [PROXY_METHODS.SUBSCRIPTION_SELECT]: (p) => {
      const id = typeof p?.id === 'string' ? p.id : '';
      const target = subscriptions.find((item) => item.id === id);
      if (!target) throw new Error(`未找到订阅: ${id}`);
      status.activeSubscriptionId = target.id;
      return cloneStatus(status);
    },

    [PROXY_METHODS.SUBSCRIPTION_DELETE]: (p) => {
      const id = typeof p?.id === 'string' ? p.id : '';
      subscriptions = subscriptions.filter((item) => item.id !== id);
      if (status.activeSubscriptionId === id) {
        const nextId = subscriptions[0]?.id;
        if (nextId !== undefined) {
          status.activeSubscriptionId = nextId;
        } else {
          delete status.activeSubscriptionId;
          status.running = false;
        }
      }
      return buildSubList();
    },

    [PROXY_METHODS.NODES_LIST]: () => {
      if (status.activeSubscriptionId == null) {
        return { groups: [], live: false, updatedAtMs: groupsUpdatedAtMs };
      }
      const listedGroups = status.running
        ? cloneGroups(groups)
        : groups.map((group) => ({
            ...group,
            nodes: group.nodes.map((node) => ({
              name: node.name,
              protocol: node.protocol,
              alive: true,
            })),
          }));
      return { groups: listedGroups, live: status.running, updatedAtMs: groupsUpdatedAtMs };
    },

    [PROXY_METHODS.NODES_SELECT]: (p) => {
      if (status.activeSubscriptionId == null) throw new Error('请先导入并启用订阅');
      const groupName = typeof p?.group === 'string' ? p.group : '';
      const nodeName = typeof p?.node === 'string' ? p.node : '';
      const targetGroup = groups.find((item) => item.name === groupName);
      if (!targetGroup) throw new Error(`未找到策略组: ${groupName}`);
      if (!targetGroup.selectable) throw new Error(`策略组 ${groupName} 不支持手动切换节点`);
      const targetNode = targetGroup.nodes.find((item) => item.name === nodeName);
      if (!targetNode) throw new Error(`策略组 ${groupName} 中不存在节点 ${nodeName}`);
      targetGroup.selected = targetNode.name;
      groupsUpdatedAtMs = Date.now();
      return { group: targetGroup.name, selected: targetGroup.selected };
    },

    [PROXY_METHODS.NODES_TEST_DELAY]: (p) => {
      if (!status.running) throw new Error('代理尚未启动，请先启动代理后再测速');
      const nodeName = typeof p?.node === 'string' ? p.node : '';
      probeTick += 1;
      const delayMs = syntheticDelayForNode(nodeName, probeTick);
      applyNodeDelay(nodeName, delayMs);
      return { node: nodeName, delayMs };
    },

    [PROXY_METHODS.NODES_TEST_GROUP_DELAY]: (p) => {
      if (!status.running) throw new Error('代理尚未启动，请先启动代理后再测速');
      const groupName = typeof p?.group === 'string' ? p.group : '';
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
      if (targetGroup.groupType === 'URLTest' && bestNode) targetGroup.selected = bestNode;
      return { group: targetGroup.name, delays };
    },
  };

  const onMockPluginInvoke = (method: string, params?: unknown): unknown => {
    if (Object.hasOwn(handlers, method)) {
      const handler = handlers[method as keyof ProxyRpcMethodMap] as (input: unknown) => unknown;
      return handler(params);
    }
    throw new Error(`Unsupported mock RPC method: ${method}`);
  };

  const onMockRpc: MockRpcHandler = (method, params) => {
    if (method === 'config.get') {
      return { panel: { themeId: 'coloros-glass', colorMode: 'system' } };
    }
    if (method === 'haptics.trigger') return { ok: true };
    if (method === 'clipboard.get') return { text: 'https://sub.example.invalid/clash' };
    return onMockPluginInvoke(method, params);
  };

  return { onMockRpc, onMockPluginInvoke, invoke: onMockPluginInvoke };
}
