/**
 * Subscription CRUD and smart-environment evaluation state helpers for `mockProxyBridge.ts`.
 */

import {
  cloneSettings,
  cloneStatus,
  cloneSubscription,
  redactDisplayUrl,
} from './mockProxyFixtures.ts';
import type {
  ProxySettingsResponse,
  ProxyStatusResponse,
  SubscriptionIdParams,
  SubscriptionImportParams,
  SubscriptionImportResponse,
  SubscriptionListResponse,
  SubscriptionRefreshResponse,
  SubscriptionSummary,
  UpdateSubscriptionParams,
} from './types.ts';

export interface MockSubStore {
  nextSeq: () => number;
  getList: () => SubscriptionSummary[];
  setList: (next: SubscriptionSummary[]) => void;
  status: ProxyStatusResponse;
}

export function buildMockSubscriptionList(store: MockSubStore): SubscriptionListResponse {
  return {
    subscriptions: store.getList().map(cloneSubscription),
    ...(store.status.activeSubscriptionId !== undefined
      ? { activeId: store.status.activeSubscriptionId }
      : {}),
  };
}

export function evaluateMockSmartToggle(
  settings: ProxySettingsResponse,
  status: ProxyStatusResponse,
): ProxySettingsResponse {
  const ssid = settings.smartState.currentSsid;
  const isTrusted = ssid != null && settings.smartToggle.trustedSsids.includes(ssid);
  if (isTrusted) {
    settings.smartState.environment = 'trusted_wifi';
    settings.smartState.reason = `Trusted Wi-Fi matched (${ssid})`;
    if (settings.smartToggle.enabled && settings.smartToggle.autoDisableOnLan && status.running) {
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
}

export function updateMockSubscription(
  store: MockSubStore,
  p: UpdateSubscriptionParams | undefined,
): SubscriptionRefreshResponse {
  const id = typeof p?.id === 'string' ? p.id : '';
  const target = store.getList().find((item) => item.id === id);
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
}

export function importMockSubscription(
  store: MockSubStore,
  p: SubscriptionImportParams | undefined,
): SubscriptionImportResponse {
  const rawName = typeof p?.name === 'string' ? p.name.trim() : '';
  const rawUrl = typeof p?.url === 'string' ? p.url.trim() : '';
  const rawYaml = typeof p?.rawYaml === 'string' ? p.rawYaml.trim() : '';
  if (!rawName) throw new Error('订阅名称不能为空');
  if (!rawUrl && !rawYaml) throw new Error('请提供订阅链接或 YAML 内容');
  const id = `sub-mock-${store.nextSeq()}`;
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
  store.setList([...store.getList(), created]);
  if (p?.activate !== false) {
    store.status.activeSubscriptionId = created.id;
  }
  return {
    subscription: cloneSubscription(created),
    ...(store.status.activeSubscriptionId !== undefined
      ? { activeId: store.status.activeSubscriptionId }
      : {}),
  };
}

export function refreshMockSubscription(
  store: MockSubStore,
  p: SubscriptionIdParams | undefined,
): SubscriptionRefreshResponse {
  const id = typeof p?.id === 'string' ? p.id : '';
  const target = store.getList().find((item) => item.id === id);
  if (!target) throw new Error(`未找到订阅: ${id}`);
  target.updatedAtMs = Date.now();
  delete target.lastError;
  return { subscription: cloneSubscription(target) };
}

export function selectMockSubscription(
  store: MockSubStore,
  p: SubscriptionIdParams | undefined,
): ProxyStatusResponse {
  const id = typeof p?.id === 'string' ? p.id : '';
  const target = store.getList().find((item) => item.id === id);
  if (!target) throw new Error(`未找到订阅: ${id}`);
  store.status.activeSubscriptionId = target.id;
  return cloneStatus(store.status);
}

export function deleteMockSubscription(
  store: MockSubStore,
  p: SubscriptionIdParams | undefined,
): SubscriptionListResponse {
  const id = typeof p?.id === 'string' ? p.id : '';
  const remaining = store.getList().filter((item) => item.id !== id);
  store.setList(remaining);
  if (store.status.activeSubscriptionId === id) {
    const nextId = remaining[0]?.id;
    if (nextId !== undefined) {
      store.status.activeSubscriptionId = nextId;
    } else {
      delete store.status.activeSubscriptionId;
      store.status.running = false;
    }
  }
  return buildMockSubscriptionList(store);
}
