/**
 * Single subscription profile card rendering redacted origin, quota usage, and CRUD actions.
 */

import { Badge, Button, Card, cn, ProgressBar } from '@pochita/ui';
import { Check, RefreshCw, Trash2 } from 'lucide-react';
import { formatBytes, formatExpireDate } from '../formatters.ts';
import type { SubscriptionSummary } from '../types.ts';

/** Props for {@link SubscriptionCard}. */
export interface SubscriptionCardProps {
  subscription: SubscriptionSummary;
  isActive: boolean;
  isRefreshing: boolean;
  onSelectSubscription: (id: string) => void;
  onRefreshSubscription: (id: string) => void;
  onDeleteSubscription: (id: string) => void;
}

/**
 * Renders a stored subscription card with quota progress bar, expiration date, and action buttons.
 */
export function SubscriptionCard({
  subscription: sub,
  isActive,
  isRefreshing,
  onSelectSubscription,
  onRefreshSubscription,
  onDeleteSubscription,
}: SubscriptionCardProps) {
  const usedBytes = sub.userInfo ? sub.userInfo.uploadBytes + sub.userInfo.downloadBytes : 0;
  const totalBytes = sub.userInfo?.totalBytes ?? 0;
  const usagePercent =
    totalBytes > 0 ? Math.min(100, Math.round((usedBytes / totalBytes) * 100)) : 0;
  const barTone = usagePercent >= 90 ? 'danger' : usagePercent >= 75 ? 'warning' : 'accent';

  return (
    <li>
      <Card
        className={cn(
          'flex flex-col gap-2 p-3',
          isActive && 'border-[color-mix(in_oklab,var(--accent)_45%,transparent)]',
        )}
      >
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5">
              <span className="truncate text-xs font-semibold text-[var(--text-primary)]">
                {sub.name}
              </span>
              <Badge variant={isActive ? 'success' : 'neutral'} dot={isActive}>
                {isActive ? '当前使用' : '待命'}
              </Badge>
            </div>
            <p className="mt-0.5 truncate text-[11px] text-[var(--text-secondary)]">
              {sub.displayUrl ?? '离线 YAML 配置'} · {sub.nodeCount} 节点 / {sub.groupCount} 分组
            </p>
          </div>

          <div className="flex shrink-0 items-center gap-1">
            {!isActive ? (
              <Button size="sm" variant="pill" onClick={() => onSelectSubscription(sub.id)}>
                <Check className="size-3.5" />
                <span>启用</span>
              </Button>
            ) : null}
            {sub.hasRemoteUrl ? (
              <Button
                size="icon-sm"
                variant="secondary"
                disabled={isRefreshing}
                aria-label={`刷新订阅 ${sub.name}`}
                onClick={() => onRefreshSubscription(sub.id)}
              >
                <RefreshCw className={cn('size-3.5', isRefreshing && 'animate-spin')} />
              </Button>
            ) : null}
            <Button
              size="icon-sm"
              variant="danger"
              aria-label={`删除订阅 ${sub.name}`}
              onClick={() => onDeleteSubscription(sub.id)}
            >
              <Trash2 className="size-3.5" />
            </Button>
          </div>
        </div>

        {sub.userInfo && totalBytes > 0 ? (
          <div className="flex flex-col gap-1">
            <ProgressBar
              size="sm"
              value={usagePercent}
              tone={barTone}
              label={`流量 ${formatBytes(usedBytes)} / ${formatBytes(totalBytes)}`}
              showValue
            />
            <span className="text-[11px] text-[var(--text-secondary)]">
              到期时间：{formatExpireDate(sub.userInfo.expireEpochSecs)}
            </span>
          </div>
        ) : null}

        {sub.lastError ? (
          <p className="text-[11px] text-[var(--danger)]">上次更新异常：{sub.lastError}</p>
        ) : null}
      </Card>
    </li>
  );
}
