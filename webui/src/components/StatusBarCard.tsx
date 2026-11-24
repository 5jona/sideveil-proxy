/**
 * Top status bar card displaying active subscription, core readiness badge, master power switch,
 * traffic mode selector, live throughput/connections strip with 1-tap connection flush,
 * optional foreground-app split-tunneling chip, and fallback/error banners.
 */

import {
  Badge,
  Button,
  Card,
  cn,
  SegmentedControl,
  type SegmentedControlOption,
  StatusBanner,
  Switch,
} from '@gojona/ui';
import { ArrowDown, ArrowUp, Layers, Shield, ShieldAlert, ShieldCheck, Trash2 } from 'lucide-react';
import { isPackageRouted } from '../appRoutingHelpers.ts';
import { formatSpeed } from '../formatters.ts';
import type {
  AppRoutingConfig,
  ProxyMode,
  ProxyStatusResponse,
  ProxyTrafficResponse,
} from '../types.ts';

const PROXY_MODE_OPTIONS: readonly SegmentedControlOption<ProxyMode>[] = [
  { value: 'rule', label: '规则' },
  { value: 'global', label: '全局' },
  { value: 'direct', label: '直连' },
];

/** Props for {@link StatusBarCard}. */
export interface StatusBarCardProps {
  status: ProxyStatusResponse;
  activeSubscriptionName: string | null;
  hasSubscription?: boolean;
  busy?: boolean;
  traffic?: ProxyTrafficResponse | null;
  closingConnections?: boolean;
  foregroundPackage?: string | null;
  appRouting?: AppRoutingConfig;
  savingAppRouting?: boolean;
  onToggleEnabled: (enabled: boolean) => void;
  onChangeProxyMode: (mode: ProxyMode) => void;
  onCloseConnections?: () => Promise<void> | void;
  onToggleAppPackage?: (packageName: string) => Promise<void> | void;
}

/**
 * Renders the primary proxy control summary card at the top of the drawer.
 */
export function StatusBarCard({
  status,
  activeSubscriptionName,
  hasSubscription,
  busy = false,
  traffic = null,
  closingConnections = false,
  foregroundPackage = null,
  appRouting,
  savingAppRouting = false,
  onToggleEnabled,
  onChangeProxyMode,
  onCloseConnections,
  onToggleAppPackage,
}: StatusBarCardProps) {
  const effectiveHasSubscription = hasSubscription ?? status.activeSubscriptionId != null;
  const statusBadge = !status.coreAvailable
    ? { label: '内核未就绪', variant: 'warning' as const, pulse: false }
    : status.running
      ? { label: '运行中', variant: 'success' as const, pulse: true }
      : { label: '已停止', variant: 'neutral' as const, pulse: false };

  const routingLabel = status.routingMode === 'tun' ? 'TUN 透明' : '本地端口';
  const fgRouted =
    foregroundPackage && appRouting ? isPackageRouted(appRouting, foregroundPackage) : true;

  return (
    <div className="flex flex-col gap-2">
      <Card className="flex flex-col gap-2 p-3">
        <div className="flex items-center justify-between gap-2.5">
          <div className="flex min-w-0 flex-1 items-center gap-2.5">
            <div
              className="flex size-8 shrink-0 items-center justify-center rounded-[var(--radius-control)] bg-[var(--accent-soft)] text-[var(--accent)]"
              aria-hidden="true"
            >
              {!status.coreAvailable ? (
                <ShieldAlert className="size-4" />
              ) : status.running ? (
                <ShieldCheck className="size-4" />
              ) : (
                <Shield className="size-4" />
              )}
            </div>
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-1.5">
                <span className="truncate text-xs font-semibold text-[var(--text-primary)]">
                  {activeSubscriptionName ?? '未激活订阅'}
                </span>
                <Badge variant={statusBadge.variant} dot pulse={statusBadge.pulse}>
                  {statusBadge.label}
                </Badge>
              </div>
              <p className="mt-0.5 truncate text-[11px] text-[var(--text-secondary)]">
                {routingLabel} · 127.0.0.1:{status.mixedPort}
              </p>
            </div>
          </div>

          <Switch
            checked={status.running}
            disabled={busy || !effectiveHasSubscription}
            onCheckedChange={onToggleEnabled}
            aria-label="代理总开关"
          />
        </div>

        <SegmentedControl
          options={PROXY_MODE_OPTIONS}
          value={status.proxyMode}
          onValueChange={onChangeProxyMode}
          size="sm"
          fullWidth
          ariaLabel="代理模式切换"
        />

        {status.running ? (
          <div className="flex items-center justify-between gap-2 rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-2.5 py-1.5">
            <div className="flex min-w-0 flex-1 items-center gap-2 text-[11px] text-[var(--text-secondary)] tabular-nums">
              <span className="inline-flex shrink-0 items-center gap-0.5 text-[var(--text-primary)]">
                <ArrowUp className="size-3 text-[var(--accent)]" aria-hidden="true" />
                {formatSpeed(traffic?.upBps ?? 0)}
              </span>
              <span aria-hidden="true">·</span>
              <span className="inline-flex shrink-0 items-center gap-0.5 text-[var(--text-primary)]">
                <ArrowDown className="size-3 text-[var(--success)]" aria-hidden="true" />
                {formatSpeed(traffic?.downBps ?? 0)}
              </span>
              <span aria-hidden="true">·</span>
              <span className="truncate">{traffic?.activeConnections ?? 0} 连接</span>
            </div>
            {onCloseConnections ? (
              <Button
                size="icon-sm"
                variant="ghost"
                disabled={closingConnections}
                aria-label="清理全部活跃连接"
                title="清理连接"
                onClick={() => void onCloseConnections()}
              >
                <Trash2 className={cn('size-3.5', closingConnections && 'animate-pulse')} />
              </Button>
            ) : null}
          </div>
        ) : null}

        {foregroundPackage && onToggleAppPackage ? (
          <div className="flex items-center justify-between gap-2 rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-2.5 py-1.5">
            <div className="flex min-w-0 flex-1 items-center gap-1.5">
              <Layers className="size-3 shrink-0 text-[var(--text-secondary)]" aria-hidden="true" />
              <span className="shrink-0 text-[11px] text-[var(--text-secondary)]">当前应用</span>
              <span
                className="min-w-0 truncate font-mono text-[11px] text-[var(--text-primary)]"
                title={foregroundPackage}
              >
                {foregroundPackage}
              </span>
            </div>
            <Button
              size="sm"
              variant={fgRouted ? 'pill' : 'secondary'}
              disabled={busy || savingAppRouting}
              aria-label={`切换当前应用 ${foregroundPackage} 分流状态`}
              onClick={() => void onToggleAppPackage(foregroundPackage)}
            >
              <span>{fgRouted ? '代理中' : '已直连'}</span>
            </Button>
          </div>
        ) : null}
      </Card>

      {status.fallbackActive ? (
        <StatusBanner
          tone="warning"
          title="已自动降级至本地端口模式"
          description="TUN 路由接管异常触发防断网回滚，当前仅保留本地混合端口代理。"
        />
      ) : null}

      {status.lastError ? (
        <StatusBanner tone="danger" title="内核或配置异常" description={status.lastError} />
      ) : null}
    </div>
  );
}
