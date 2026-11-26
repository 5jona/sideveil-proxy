/**
 * Top status bar card displaying active subscription, derived run state badge, master switch,
 * traffic mode selector, live throughput/connections strip, foreground app split-tunnel chip,
 * and consolidated crash/subscription alert banners.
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
import {
  Activity,
  ArrowDown,
  ArrowUp,
  Layers,
  Shield,
  ShieldAlert,
  ShieldCheck,
  Trash2,
} from 'lucide-react';
import { memo } from 'react';
import { isPackageRouted } from '../appRoutingHelpers.ts';
import { formatSpeed } from '../formatters.ts';
import {
  buildStatusAlertBanner,
  describeRunState,
  type SubscriptionHealthAlert,
} from '../statusHelpers.ts';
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
  subscriptionAlert?: SubscriptionHealthAlert | null;
  hasSubscription?: boolean;
  busy?: boolean;
  compact?: boolean;
  showCoreVersion?: boolean;
  traffic?: ProxyTrafficResponse | null;
  closingConnections?: boolean;
  foregroundPackage?: string | null;
  appRouting?: AppRoutingConfig;
  savingAppRouting?: boolean;
  onToggleEnabled: (enabled: boolean) => void;
  onChangeProxyMode: (mode: ProxyMode) => void;
  onOpenDiagnostics?: () => void;
  onGoToSubscriptions?: () => void;
  onCloseConnections?: () => Promise<void> | void;
  onToggleAppPackage?: (packageName: string) => Promise<void> | void;
}

/**
 * Renders the primary proxy control summary card shared by SideVeil Drawer and KernelSU Manager.
 */
export const StatusBarCard = memo(function StatusBarCard({
  status,
  activeSubscriptionName,
  subscriptionAlert = null,
  hasSubscription,
  busy = false,
  compact = false,
  showCoreVersion = false,
  traffic = null,
  closingConnections = false,
  foregroundPackage = null,
  appRouting,
  savingAppRouting = false,
  onToggleEnabled,
  onChangeProxyMode,
  onOpenDiagnostics,
  onGoToSubscriptions,
  onCloseConnections,
  onToggleAppPackage,
}: StatusBarCardProps) {
  const effectiveHasSubscription = hasSubscription ?? status.activeSubscriptionId != null;
  const presentation = describeRunState(status);
  const alertBanner = buildStatusAlertBanner(status);
  const showForegroundRouting = Boolean(foregroundPackage && onToggleAppPackage);
  const fgRouted =
    foregroundPackage && appRouting ? isPackageRouted(appRouting, foregroundPackage) : true;

  return (
    <div className={cn('flex flex-col', compact ? 'gap-1.5' : 'gap-2')}>
      <Card className={cn('flex flex-col', compact ? 'gap-2 p-2.5' : 'gap-2.5 p-3')}>
        <div className="flex items-center justify-between gap-2">
          <div className="flex min-w-0 flex-1 items-center gap-2">
            <div
              className={cn(
                'flex shrink-0 items-center justify-center rounded-[var(--radius-control)] bg-[var(--accent-soft)] text-[var(--accent)]',
                compact ? 'size-7' : 'size-8',
              )}
              aria-hidden="true"
            >
              {!status.coreAvailable || presentation.runState === 'crashed' ? (
                <ShieldAlert className="size-4" />
              ) : status.running ? (
                <ShieldCheck className="size-4" />
              ) : (
                <Shield className="size-4" />
              )}
            </div>
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="truncate text-xs font-semibold text-[var(--text-primary)]">
                  {activeSubscriptionName ?? '未选择订阅'}
                </span>
                <Badge variant={presentation.badgeVariant} dot pulse={presentation.pulse}>
                  {presentation.badgeLabel}
                </Badge>
                {showCoreVersion && status.coreVersion ? (
                  <Badge variant="neutral" className="font-mono text-[10px]">
                    {status.coreVersion}
                  </Badge>
                ) : null}
              </div>
              <p className="mt-0.5 truncate text-[11px] text-[var(--text-secondary)]">
                {presentation.routingSubtitle}
              </p>
            </div>
          </div>

          <Switch
            checked={status.running}
            disabled={
              busy || (!status.running && (!status.coreAvailable || !effectiveHasSubscription))
            }
            onCheckedChange={onToggleEnabled}
            aria-label={status.running ? '关闭代理总开关' : '开启代理总开关'}
          />
        </div>

        <div
          className={cn(
            'flex flex-col gap-2',
            !compact && status.running && 'md:grid md:grid-cols-2 md:items-center',
          )}
        >
          <SegmentedControl
            options={PROXY_MODE_OPTIONS}
            value={status.proxyMode}
            onValueChange={onChangeProxyMode}
            size="sm"
            fullWidth
            ariaLabel="代理分流模式切换"
          />

          {status.running ? (
            <div
              className={cn(
                'flex items-center justify-between gap-2 rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)]',
                compact ? 'px-2 py-1' : 'px-2.5 py-1.5',
              )}
            >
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
        </div>

        {showForegroundRouting && foregroundPackage && onToggleAppPackage ? (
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

      {alertBanner ? (
        <StatusBanner
          tone={alertBanner.tone}
          title={alertBanner.title}
          description={alertBanner.description}
          action={
            alertBanner.canOpenDiagnostics && onOpenDiagnostics ? (
              <Button
                size="sm"
                variant="secondary"
                aria-label="打开网络测试页面排查"
                onClick={onOpenDiagnostics}
              >
                <Activity className="size-3" />
                <span>去排查</span>
              </Button>
            ) : undefined
          }
        />
      ) : null}

      {subscriptionAlert ? (
        <StatusBanner
          tone={subscriptionAlert.tone}
          title={subscriptionAlert.kind === 'expired' ? '当前订阅已到期' : '当前订阅流量耗尽'}
          description={subscriptionAlert.message}
          action={
            onGoToSubscriptions ? (
              <Button
                size="sm"
                variant="secondary"
                aria-label="前往订阅管理页更新配置"
                onClick={onGoToSubscriptions}
              >
                <span>管理订阅</span>
              </Button>
            ) : undefined
          }
        />
      ) : null}
    </div>
  );
});
