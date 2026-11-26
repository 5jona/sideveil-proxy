/**
 * Browser preview mock JSON-RPC 2.0 handler implementing all 30 SideVeil Proxy methods.
 */

import type { MockExecHandler, MockRpcHandler } from '@gojona/bridge';
import { applyToggleAppPackage, sanitizePackageList } from './appRoutingHelpers.ts';
import { createMockCoreUpdateController } from './mockCoreUpdate.ts';
import {
  applyMockAdvancedConfig,
  cloneGroups,
  cloneSettings,
  cloneStatus,
  createInitialMockGroups,
  createInitialMockSettings,
  createInitialMockStatus,
  createInitialMockSubscriptions,
  syntheticDelayForNode,
} from './mockProxyFixtures.ts';
import {
  buildMockSubscriptionList,
  deleteMockSubscription,
  importMockSubscription,
  type MockSubStore,
  refreshMockSubscription,
  selectMockSubscription,
  updateMockSubscription,
} from './mockProxySubscriptions.ts';
import {
  buildMockConnectivityTest,
  buildMockDiagnostics,
  buildMockEgressIp,
  buildMockTraffic,
  createInitialMockConnections,
  filterMockConnections,
} from './mockProxyTelemetry.ts';
import { APP_ROUTING_MODE_VALUES, PROXY_METHODS, type ProxyRpcMethodMap } from './types.ts';

type ProxyRpcHandlers = {
  [M in keyof ProxyRpcMethodMap]: (
    params: ProxyRpcMethodMap[M]['params'],
  ) => ProxyRpcMethodMap[M]['result'];
};

export interface MockProxyHandlers {
  onMockRpc: MockRpcHandler;
  onMockPluginInvoke: (method: string, params?: unknown) => unknown;
  onMockExec: MockExecHandler;
  invoke: (method: string, params?: unknown) => unknown;
}

export function createMockProxyHandlers(): MockProxyHandlers {
  const now = Date.now();
  let subSeq = 3;
  let probeTick = 1;
  let trafficTick = 1;
  let groupsUpdatedAtMs = now;
  let mockClipboardText = 'https://sub.example.invalid/clash';

  const status = createInitialMockStatus();
  const settings = createInitialMockSettings();
  let subscriptions = createInitialMockSubscriptions(now);
  const groups = createInitialMockGroups();
  let connections = createInitialMockConnections();
  const coreUpdater = createMockCoreUpdateController(status);

  const subStore: MockSubStore = {
    nextSeq: () => subSeq++,
    getList: () => subscriptions,
    setList: (next) => {
      subscriptions = next;
    },
    status,
  };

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

  const handlers: ProxyRpcHandlers = {
    [PROXY_METHODS.PROXY_GET_STATUS]: () => cloneStatus(status),

    [PROXY_METHODS.PROXY_SET_ENABLED]: (p) => {
      if (typeof p?.enabled === 'boolean') {
        if (p.enabled && status.activeSubscriptionId == null) {
          throw new Error('请先导入并启用订阅后再启动代理');
        }
        status.running = p.enabled;
        if (p.enabled) {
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

    [PROXY_METHODS.PROXY_SET_AUTO_UPDATE]: (p) => {
      if (typeof p?.hours === 'number' && Number.isFinite(p.hours) && p.hours >= 0) {
        status.autoUpdateHours = Math.round(p.hours);
      }
      return cloneStatus(status);
    },

    [PROXY_METHODS.PROXY_ROLLBACK_NETWORK]: () => {
      status.running = false;
      delete status.lastError;
      return cloneStatus(status);
    },

    [PROXY_METHODS.PROXY_GET_SETTINGS]: () => cloneSettings(settings),

    [PROXY_METHODS.PROXY_UPDATE_ADVANCED_CONFIG]: (p) => {
      applyMockAdvancedConfig(settings, p);
      status.mixedPort = settings.advanced.mixedPort;
      return cloneSettings(settings);
    },

    [PROXY_METHODS.PROXY_SET_APP_ROUTING]: (p) => {
      if (p && APP_ROUTING_MODE_VALUES.includes(p.mode)) {
        settings.appRouting = {
          mode: p.mode,
          packages: Array.isArray(p.packages) ? sanitizePackageList(p.packages) : [],
        };
      }
      return cloneSettings(settings);
    },

    [PROXY_METHODS.PROXY_TOGGLE_APP_PACKAGE]: (p) => {
      const pkg = typeof p?.packageName === 'string' ? p.packageName.trim() : '';
      if (!pkg || /\s/.test(pkg) || !pkg.includes('.')) {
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
      buildMockDiagnostics(status.running, settings.advanced.ipv6, status.mixedPort),

    [PROXY_METHODS.PROXY_TEST_CONNECTIVITY]: () => buildMockConnectivityTest(status.running),

    [PROXY_METHODS.PROXY_CHECK_EGRESS_IP]: () => buildMockEgressIp(status.running),

    [PROXY_METHODS.CORE_CHECK_UPDATE]: (p) => coreUpdater.checkUpdate(p),
    [PROXY_METHODS.CORE_START_UPDATE]: (p) => coreUpdater.startUpdate(p),
    [PROXY_METHODS.CORE_GET_UPDATE_STATUS]: () => coreUpdater.getUpdateStatus(),
    [PROXY_METHODS.CORE_ROLLBACK]: () => coreUpdater.rollback(),
    [PROXY_METHODS.CORE_RESTORE_BUNDLED]: () => coreUpdater.restoreBundled(),

    [PROXY_METHODS.PROXY_UPDATE_SUBSCRIPTION]: (p) => updateMockSubscription(subStore, p),
    [PROXY_METHODS.SUBSCRIPTION_LIST]: () => buildMockSubscriptionList(subStore),
    [PROXY_METHODS.SUBSCRIPTION_IMPORT]: (p) => importMockSubscription(subStore, p),
    [PROXY_METHODS.SUBSCRIPTION_REFRESH]: (p) => refreshMockSubscription(subStore, p),
    [PROXY_METHODS.SUBSCRIPTION_SELECT]: (p) => selectMockSubscription(subStore, p),
    [PROXY_METHODS.SUBSCRIPTION_DELETE]: (p) => deleteMockSubscription(subStore, p),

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
    if (method === 'clipboard.get') return { text: mockClipboardText };
    if (method === 'clipboard.set') {
      const text = (params as { text?: unknown } | undefined)?.text;
      if (typeof text === 'string') mockClipboardText = text;
      return { ok: true };
    }
    return onMockPluginInvoke(method, params);
  };

  const onMockExec: MockExecHandler = (cmd) => {
    if (cmd.includes('service.sh')) {
      return { errno: 0, stdout: 'service started (mock)', stderr: '' };
    }
    return { errno: 0, stdout: '', stderr: '' };
  };

  return { onMockRpc, onMockPluginInvoke, onMockExec, invoke: onMockPluginInvoke };
}
