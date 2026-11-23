/**
 * Shared TypeScript domain models, JSON-RPC 2.0 method/event constants, and pure formatting
 * helpers mirroring `daemon/crates/proxy-core/src/{types.rs,rpc.rs}`.
 */

export type ProxyMode = 'rule' | 'global' | 'direct';

export type RoutingMode = 'tun' | 'local';

export type DelayBadgeTone = 'success' | 'warning' | 'danger' | 'neutral';

export interface SubscriptionUserInfo {
  uploadBytes: number;
  downloadBytes: number;
  totalBytes: number;
  expireEpochSecs: number | null;
}

export interface SubscriptionSummary {
  id: string;
  name: string;
  /** Redacted display URL (scheme + host only, never exposing secret query/token paths). */
  displayUrl: string | null;
  hasRemoteUrl: boolean;
  nodeCount: number;
  groupCount: number;
  updatedAtMs: number;
  userInfo: SubscriptionUserInfo | null;
  lastError: string | null;
}

export interface ProxyNodeView {
  name: string;
  protocol: string;
  delayMs: number | null;
  alive: boolean;
}

export interface ProxyGroupView {
  name: string;
  groupType: string;
  selected: string;
  selectable: boolean;
  nodes: ProxyNodeView[];
}

export interface ProxyStatusResponse {
  running: boolean;
  coreAvailable: boolean;
  coreVersion: string | null;
  proxyMode: ProxyMode;
  routingMode: RoutingMode;
  activeSubscriptionId: string | null;
  lastError: string | null;
  fallbackActive: boolean;
  mixedPort: number;
  /** Auto-update interval in hours; 0 disables scheduled background refresh. */
  autoUpdateHours: number;
}

export interface SetEnabledParams {
  enabled: boolean;
}

export interface SetModeParams {
  mode: ProxyMode;
}

export interface SetRoutingModeParams {
  routingMode: RoutingMode;
}

export interface SetAutoUpdateParams {
  hours: number;
}

export interface SubscriptionListResponse {
  subscriptions: SubscriptionSummary[];
  activeId: string | null;
}

export interface SubscriptionImportParams {
  name: string;
  url?: string | null;
  rawYaml?: string | null;
}

export interface SubscriptionImportResponse {
  subscription: SubscriptionSummary;
  activeId: string | null;
}

export interface SubscriptionIdParams {
  id: string;
}

export interface SubscriptionRefreshResponse {
  subscription: SubscriptionSummary;
}

export interface NodesListResponse {
  groups: ProxyGroupView[];
  live?: boolean;
  updatedAtMs: number;
}

export interface SelectNodeParams {
  group: string;
  node: string;
}

export interface SelectNodeResponse {
  group: string;
  selected: string;
}

export interface TestDelayParams {
  node: string;
  url?: string | null;
  timeoutMs?: number | null;
}

export interface TestDelayResponse {
  node: string;
  delayMs: number | null;
  error: string | null;
}

export interface TestGroupDelayParams {
  group: string;
  url?: string | null;
  timeoutMs?: number | null;
}

export interface TestGroupDelayResponse {
  group: string;
  delays: Record<string, number | null>;
}

export const RPC_METHODS = {
  PROXY_GET_STATUS: 'proxy.getStatus',
  PROXY_SET_ENABLED: 'proxy.setEnabled',
  PROXY_SET_MODE: 'proxy.setMode',
  PROXY_SET_ROUTING_MODE: 'proxy.setRoutingMode',
  PROXY_SET_AUTO_UPDATE: 'proxy.setAutoUpdate',
  PROXY_ROLLBACK_NETWORK: 'proxy.rollbackNetwork',

  SUBSCRIPTION_LIST: 'subscription.list',
  SUBSCRIPTION_IMPORT: 'subscription.import',
  SUBSCRIPTION_REFRESH: 'subscription.refresh',
  SUBSCRIPTION_SELECT: 'subscription.select',
  SUBSCRIPTION_DELETE: 'subscription.delete',

  NODES_LIST: 'nodes.list',
  NODES_SELECT: 'nodes.select',
  NODES_TEST_DELAY: 'nodes.testDelay',
  NODES_TEST_GROUP_DELAY: 'nodes.testGroupDelay',
} as const;

export const PROXY_EVENTS = {
  STATUS_CHANGED: 'proxy.statusChanged',
  GROUPS_UPDATED: 'proxy.groupsUpdated',
} as const;

const BYTE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB'] as const;

/**
 * Format a byte count into a human-readable string (e.g., `12.5 GB`).
 */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return '0 B';
  }
  let value = bytes;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < BYTE_UNITS.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }
  if (unitIndex === 0) {
    return `${Math.round(value)} B`;
  }
  const formatted = value >= 100 ? value.toFixed(0) : value.toFixed(1);
  return `${formatted} ${BYTE_UNITS[unitIndex]}`;
}

/**
 * Format an optional Unix epoch timestamp (in seconds) as `YYYY-MM-DD`, or `长期有效` when absent.
 */
export function formatExpireDate(epochSecs: number | null): string {
  if (epochSecs === null || !Number.isFinite(epochSecs) || epochSecs <= 0) {
    return '长期有效';
  }
  return new Date(epochSecs * 1000).toISOString().slice(0, 10);
}

/**
 * Map a node latency measurement in milliseconds to a semantic badge tone.
 * - `< 150ms` -> `success`
 * - `< 350ms` -> `warning`
 * - `>= 350ms` or `<= 0` -> `danger`
 * - `null` (untested) -> `neutral`
 */
export function delayTone(delayMs: number | null): DelayBadgeTone {
  if (delayMs === null || delayMs === undefined || !Number.isFinite(delayMs)) {
    return 'neutral';
  }
  if (delayMs <= 0 || delayMs >= 350) {
    return 'danger';
  }
  if (delayMs < 150) {
    return 'success';
  }
  return 'warning';
}
