/**
 * Pure lifecycle state derivation, error alert synthesis, and subscription expiration/quota
 * health checks shared across StatusBarCard, NodesTab, and TestCenterTab.
 */

import { formatProxyError } from './errors.ts';
import { formatExpireCountdown } from './formatters.ts';
import type { ProxyStatusResponse, SubscriptionSummary } from './types.ts';

/** Distinct user-observable runtime states derived from daemon status. */
export type DerivedProxyRunState = 'running' | 'crashed' | 'stopped';

/** Badge and subtitle descriptor rendered in the top StatusBarCard. */
export interface RunStatePresentation {
  runState: DerivedProxyRunState;
  badgeLabel: string;
  badgeVariant: 'success' | 'warning' | 'danger' | 'accent' | 'neutral';
  pulse: boolean;
  routingSubtitle: string;
}

/** Consolidated status alert banner descriptor avoiding stacked duplicate banners. */
export interface StatusAlertBanner {
  tone: 'info' | 'warning' | 'danger';
  title: string;
  description: string;
  canOpenDiagnostics: boolean;
}

/** Active subscription quota or expiration alert descriptor. */
export interface SubscriptionHealthAlert {
  kind: 'expired' | 'exhausted';
  tone: 'danger' | 'warning';
  message: string;
}

/**
 * Derives the canonical UI run state from `ProxyStatusResponse`.
 */
export function deriveRunState(status: ProxyStatusResponse): DerivedProxyRunState {
  if (status.running) {
    return 'running';
  }
  if (status.lastError && status.lastError.trim().length > 0) {
    return 'crashed';
  }
  return 'stopped';
}

/**
 * Computes the top status badge and plain-Chinese subtitle without misleading green states
 * during `direct` mode or core crashes.
 */
export function describeRunState(status: ProxyStatusResponse): RunStatePresentation {
  const runState = deriveRunState(status);
  const portLabel = `端口 ${status.mixedPort}`;

  if (!status.coreAvailable) {
    return {
      runState,
      badgeLabel: '内核缺失',
      badgeVariant: 'warning',
      pulse: false,
      routingSubtitle: `未检测到 Mihomo 内核 · ${portLabel}`,
    };
  }

  if (runState === 'running') {
    if (status.proxyMode === 'direct') {
      return {
        runState,
        badgeLabel: '直连模式',
        badgeVariant: 'warning',
        pulse: false,
        routingSubtitle: `当前全部流量直接联网 · ${portLabel}`,
      };
    }
    return {
      runState,
      badgeLabel: '运行中',
      badgeVariant: 'success',
      pulse: true,
      routingSubtitle: `透明代理生效中 · ${portLabel}`,
    };
  }

  if (runState === 'crashed') {
    return {
      runState,
      badgeLabel: '运行异常',
      badgeVariant: 'danger',
      pulse: false,
      routingSubtitle: '已自动恢复手机默认网络',
    };
  }

  return {
    runState,
    badgeLabel: '已停止',
    badgeVariant: 'neutral',
    pulse: false,
    routingSubtitle: `透明代理 · ${portLabel}`,
  };
}

/**
 * Builds at most one consolidated status alert banner for core crashes or runtime errors.
 */
export function buildStatusAlertBanner(status: ProxyStatusResponse): StatusAlertBanner | null {
  const runState = deriveRunState(status);

  if (runState === 'crashed') {
    const localized = status.lastError ? formatProxyError(status.lastError) : '代理内核意外退出';
    return {
      tone: 'danger',
      title: '代理异常停止（已恢复默认网络）',
      description: `${localized}。手机已安全切回默认网络，请检查订阅配置或前往测试页排查。`,
      canOpenDiagnostics: true,
    };
  }

  if (status.lastError && status.lastError.trim().length > 0) {
    return {
      tone: 'danger',
      title: '最近运行异常',
      description: formatProxyError(status.lastError),
      canOpenDiagnostics: true,
    };
  }

  return null;
}

/**
 * Checks whether the active subscription is expired or out of traffic quota.
 */
export function evaluateSubscriptionHealth(
  sub?: SubscriptionSummary | null,
  nowMs: number = Date.now(),
): SubscriptionHealthAlert | null {
  if (!sub?.userInfo) return null;
  const { uploadBytes, downloadBytes, totalBytes, expireEpochSecs } = sub.userInfo;
  if (formatExpireCountdown(expireEpochSecs, nowMs) === '已到期') {
    return {
      kind: 'expired',
      tone: 'danger',
      message: `当前订阅「${sub.name}」已到期，节点可能全部超时，请续期或更新订阅。`,
    };
  }
  if (totalBytes > 0 && uploadBytes + downloadBytes >= totalBytes) {
    return {
      kind: 'exhausted',
      tone: 'danger',
      message: `当前订阅「${sub.name}」套餐流量已耗尽，请刷新订阅或切换备用线路。`,
    };
  }
  return null;
}
