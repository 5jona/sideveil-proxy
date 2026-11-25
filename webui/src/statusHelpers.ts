/**
 * Pure lifecycle state derivation, TUN fallback/crash banner synthesis, and subscription
 * expiration/quota alert checks shared across StatusBarCard, NodesTab, and SettingsTab.
 */

import { formatProxyError } from './errors.ts';
import { formatExpireCountdown } from './formatters.ts';
import type { ProxyStatusResponse, SmartToggleRuntimeState, SubscriptionSummary } from './types.ts';

/** Distinct user-observable runtime states derived from daemon status and smart-toggle state. */
export type DerivedProxyRunState = 'running' | 'fallback' | 'crashed' | 'smartPaused' | 'stopped';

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
  canRetryTun: boolean;
  canOpenDiagnostics: boolean;
}

/** Active subscription quota or expiration alert descriptor. */
export interface SubscriptionHealthAlert {
  kind: 'expired' | 'exhausted';
  tone: 'danger' | 'warning';
  message: string;
}

/**
 * Derives the canonical UI run state from `ProxyStatusResponse` and `SmartToggleRuntimeState`.
 */
export function deriveRunState(
  status: ProxyStatusResponse,
  smartState?: SmartToggleRuntimeState | null,
): DerivedProxyRunState {
  if (status.running) {
    return status.fallbackActive ? 'fallback' : 'running';
  }
  if (smartState?.autoPaused) {
    return 'smartPaused';
  }
  if (status.lastError && status.lastError.trim().length > 0) {
    return 'crashed';
  }
  return 'stopped';
}

/**
 * Returns `true` when Android TUN transparent interception is configured without fallback degradation.
 */
export function isEffectiveTunMode(status: ProxyStatusResponse): boolean {
  return status.routingMode === 'tun' && !status.fallbackActive;
}

function formatSmartPauseEnv(smartState?: SmartToggleRuntimeState | null): string {
  if (!smartState) return '受信任网络环境';
  if (smartState.environment === 'openclash') return '已检测到旁路由 OpenClash';
  if (smartState.environment === 'trusted_wifi') {
    return smartState.currentSsid
      ? `已连接受信任 Wi-Fi「${smartState.currentSsid}」`
      : '已匹配受信任 Wi-Fi';
  }
  return '智能环境策略生效';
}

/**
 * Computes the top status badge and routing endpoint subtitle without misleading green states
 * during TUN fallback, `direct` mode, core crashes, or smart auto-pause.
 */
export function describeRunState(
  status: ProxyStatusResponse,
  smartState?: SmartToggleRuntimeState | null,
): RunStatePresentation {
  const runState = deriveRunState(status, smartState);
  const portEndpoint = `127.0.0.1:${status.mixedPort}`;

  if (!status.coreAvailable) {
    return {
      runState,
      badgeLabel: '内核未就绪',
      badgeVariant: 'warning',
      pulse: false,
      routingSubtitle: `缺少 Mihomo 内核 · ${portEndpoint}`,
    };
  }

  if (runState === 'fallback') {
    return {
      runState,
      badgeLabel: '降级本地',
      badgeVariant: 'warning',
      pulse: false,
      routingSubtitle: `TUN 回退 · 仅本地端口 ${portEndpoint}`,
    };
  }

  if (runState === 'running') {
    if (status.proxyMode === 'direct') {
      return {
        runState,
        badgeLabel: '全直连中',
        badgeVariant: 'warning',
        pulse: false,
        routingSubtitle: `直连绕过节点 · ${portEndpoint}`,
      };
    }
    const modeLabel = status.routingMode === 'tun' ? 'TUN 透明' : '本地端口';
    return {
      runState,
      badgeLabel: '运行中',
      badgeVariant: 'success',
      pulse: true,
      routingSubtitle: `${modeLabel} · ${portEndpoint}`,
    };
  }

  if (runState === 'smartPaused') {
    return {
      runState,
      badgeLabel: '智能暂停',
      badgeVariant: 'accent',
      pulse: false,
      routingSubtitle: formatSmartPauseEnv(smartState),
    };
  }

  if (runState === 'crashed') {
    return {
      runState,
      badgeLabel: '异常停止',
      badgeVariant: 'danger',
      pulse: false,
      routingSubtitle: '已自动清理路由恢复宿主机直连',
    };
  }

  const configuredLabel = status.routingMode === 'tun' ? '预设 TUN 透明' : '预设本地端口';
  return {
    runState,
    badgeLabel: '已停止',
    badgeVariant: 'neutral',
    pulse: false,
    routingSubtitle: `${configuredLabel} · ${portEndpoint}`,
  };
}

/**
 * Builds at most one consolidated status alert banner so `fallbackActive` and `lastError`
 * never stack redundantly or falsely claim local port availability when Mihomo is stopped.
 */
export function buildStatusAlertBanner(
  status: ProxyStatusResponse,
  smartState?: SmartToggleRuntimeState | null,
): StatusAlertBanner | null {
  const runState = deriveRunState(status, smartState);

  if (runState === 'fallback') {
    return {
      tone: 'warning',
      title: 'TUN 透明接管异常，已降级为纯本地端口',
      description:
        '防断网保护已回滚策略路由，当前手机应用未走透明代理（仅 127.0.0.1 混合端口可用）。可重试 TUN 或运行诊断排查。',
      canRetryTun: true,
      canOpenDiagnostics: true,
    };
  }

  if (runState === 'crashed') {
    const localized = status.lastError ? formatProxyError(status.lastError) : '代理内核意外退出';
    return {
      tone: 'danger',
      title: '代理内核未运行（已回滚宿主机网络）',
      description: `${localized}。系统网络已安全恢复直连，请检查配置或运行诊断。`,
      canRetryTun: false,
      canOpenDiagnostics: true,
    };
  }

  if (runState === 'smartPaused') {
    return {
      tone: 'info',
      title: '智能环境切换已自动暂停代理',
      description: `${formatSmartPauseEnv(smartState)}，离开局域网后将自动恢复；也可直接打开总开关手动接管。`,
      canRetryTun: false,
      canOpenDiagnostics: false,
    };
  }

  if (status.lastError && status.lastError.trim().length > 0) {
    return {
      tone: 'danger',
      title: '最近运行异常',
      description: formatProxyError(status.lastError),
      canRetryTun: false,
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
