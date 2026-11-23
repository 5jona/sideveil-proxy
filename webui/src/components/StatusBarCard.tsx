/**
 * Top status bar card displaying active subscription, core readiness badge, master enable switch,
 * ClashMeta traffic mode selector (`rule` / `global` / `direct`), and fallback/error banners.
 */

import {
  Badge,
  Card,
  SegmentedControl,
  type SegmentedControlOption,
  StatusBanner,
  Switch,
} from '@pochita/ui';
import { Shield, ShieldAlert, ShieldCheck } from 'lucide-react';
import type { ProxyMode, ProxyStatusResponse } from '../types.ts';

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
  onToggleEnabled: (enabled: boolean) => void;
  onChangeProxyMode: (mode: ProxyMode) => void;
}

/**
 * Renders the primary proxy control summary card at the top of the drawer.
 */
export function StatusBarCard({
  status,
  activeSubscriptionName,
  hasSubscription,
  busy = false,
  onToggleEnabled,
  onChangeProxyMode,
}: StatusBarCardProps) {
  const effectiveHasSubscription = hasSubscription ?? status.activeSubscriptionId != null;
  const statusBadge = !status.coreAvailable
    ? { label: '内核未就绪', variant: 'warning' as const, pulse: false }
    : status.running
      ? { label: '运行中', variant: 'success' as const, pulse: true }
      : { label: '已停止', variant: 'neutral' as const, pulse: false };

  const routingLabel = status.routingMode === 'tun' ? 'TUN 透明' : '本地端口';

  return (
    <div className="flex flex-col gap-2">
      <Card className="flex flex-col gap-2.5 p-3">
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
