/**
 * Single subscription profile card rendering redacted origin, quota usage, decoupled expiry
 * countdown (including unlimited-traffic plans), relative update time, inline edit, and
 * 2-step delete confirmation.
 */

import { Badge, Button, Card, cn, ProgressBar } from '@gojona/ui';
import { Check, Pencil, RefreshCw, Trash2, X } from 'lucide-react';
import { useState } from 'react';
import { formatProxyError } from '../errors.ts';
import {
  formatBytes,
  formatExpireCountdown,
  formatExpireDate,
  formatUpdatedRelative,
} from '../formatters.ts';
import type { SubscriptionSummary, UpdateSubscriptionParams } from '../types.ts';
import { SubscriptionEditPanel } from './SubscriptionEditPanel.tsx';

/** Props for {@link SubscriptionCard}. */
export interface SubscriptionCardProps {
  subscription: SubscriptionSummary;
  isActive: boolean;
  isRefreshing: boolean;
  isUpdating?: boolean;
  isSelecting?: boolean;
  isDeleting?: boolean;
  onSelectSubscription: (id: string) => void;
  onRefreshSubscription: (id: string) => void;
  onUpdateSubscription: (params: UpdateSubscriptionParams) => Promise<void> | void;
  onDeleteSubscription: (id: string) => void;
}

/**
 * Renders a stored subscription card with inline editing, quota/expiry readouts, and safe CRUD.
 */
export function SubscriptionCard({
  subscription: sub,
  isActive,
  isRefreshing,
  isUpdating = false,
  isSelecting = false,
  isDeleting = false,
  onSelectSubscription,
  onRefreshSubscription,
  onUpdateSubscription,
  onDeleteSubscription,
}: SubscriptionCardProps) {
  const [editing, setEditing] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);

  const usedBytes = sub.userInfo ? sub.userInfo.uploadBytes + sub.userInfo.downloadBytes : 0;
  const totalBytes = sub.userInfo?.totalBytes ?? 0;
  const usagePercent =
    totalBytes > 0 ? Math.min(100, Math.round((usedBytes / totalBytes) * 100)) : 0;
  const barTone = usagePercent >= 90 ? 'danger' : usagePercent >= 75 ? 'warning' : 'accent';
  const expireDate = formatExpireDate(sub.userInfo?.expireEpochSecs);
  const countdown = formatExpireCountdown(sub.userInfo?.expireEpochSecs);
  const updatedLabel = formatUpdatedRelative(sub.updatedAtMs);
  const cardBusy = isRefreshing || isUpdating || isSelecting || isDeleting;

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
              {sub.displayUrl ?? '离线配置'} · {sub.nodeCount} 节点 / {sub.groupCount} 分组 ·{' '}
              {updatedLabel}
            </p>
          </div>

          <div className="flex shrink-0 items-center gap-1">
            {!isActive ? (
              <Button
                size="sm"
                variant="pill"
                disabled={cardBusy}
                aria-label={`启用订阅 ${sub.name}`}
                onClick={() => onSelectSubscription(sub.id)}
              >
                <Check className="size-3.5" />
                <span>{isSelecting ? '启用中...' : '启用'}</span>
              </Button>
            ) : null}
            <Button
              size="icon-sm"
              variant={editing ? 'pill' : 'secondary'}
              disabled={cardBusy}
              aria-label={editing ? `取消编辑订阅 ${sub.name}` : `编辑订阅 ${sub.name}`}
              onClick={() => {
                setConfirmDelete(false);
                setEditing((prev) => !prev);
              }}
            >
              {editing ? <X className="size-3.5" /> : <Pencil className="size-3.5" />}
            </Button>
            {sub.hasRemoteUrl ? (
              <Button
                size="icon-sm"
                variant="secondary"
                disabled={cardBusy}
                aria-label={`刷新订阅 ${sub.name}`}
                onClick={() => onRefreshSubscription(sub.id)}
              >
                <RefreshCw className={cn('size-3.5', isRefreshing && 'animate-spin')} />
              </Button>
            ) : null}
            <Button
              size="icon-sm"
              variant="danger"
              disabled={cardBusy}
              aria-label={`删除订阅 ${sub.name}`}
              onClick={() => {
                setEditing(false);
                setConfirmDelete((prev) => !prev);
              }}
            >
              <Trash2 className="size-3.5" />
            </Button>
          </div>
        </div>

        {confirmDelete ? (
          <div className="flex items-center justify-between gap-2 rounded-[var(--radius-control)] border border-[color-mix(in_oklab,var(--danger)_35%,transparent)] bg-[var(--surface-elevated)] px-2.5 py-2">
            <span className="min-w-0 flex-1 text-[11px] text-[var(--text-primary)]">
              确认删除「{sub.name}」？{!sub.hasRemoteUrl ? '离线配置删除后无法恢复。' : ''}
            </span>
            <div className="flex shrink-0 items-center gap-1">
              <Button
                size="sm"
                variant="secondary"
                disabled={isDeleting}
                aria-label={`取消删除订阅 ${sub.name}`}
                onClick={() => setConfirmDelete(false)}
              >
                取消
              </Button>
              <Button
                size="sm"
                variant="danger"
                disabled={isDeleting}
                aria-label={`确认删除订阅 ${sub.name}`}
                onClick={() => {
                  setConfirmDelete(false);
                  onDeleteSubscription(sub.id);
                }}
              >
                {isDeleting ? '删除中...' : '确认删除'}
              </Button>
            </div>
          </div>
        ) : null}

        {editing ? (
          <SubscriptionEditPanel
            subscription={sub}
            isUpdating={isUpdating}
            onSave={onUpdateSubscription}
            onCancel={() => setEditing(false)}
          />
        ) : null}

        {sub.userInfo ? (
          <div className="flex flex-col gap-1">
            {totalBytes > 0 ? (
              <ProgressBar
                size="sm"
                value={usagePercent}
                tone={barTone}
                label={`流量 ${formatBytes(usedBytes)} / ${formatBytes(totalBytes)}`}
                showValue
              />
            ) : usedBytes > 0 ? (
              <span className="text-[11px] text-[var(--text-secondary)] tabular-nums">
                已用流量：{formatBytes(usedBytes)}（不限总量）
              </span>
            ) : null}
            <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--text-secondary)]">
              <span>到期时间：{expireDate}</span>
              {countdown ? (
                <Badge variant={countdown === '已到期' ? 'danger' : 'neutral'}>{countdown}</Badge>
              ) : null}
            </div>
          </div>
        ) : null}

        {sub.lastError ? (
          <div className="flex items-center justify-between gap-2 rounded-[var(--radius-control)] border border-[color-mix(in_oklab,var(--danger)_35%,transparent)] bg-[var(--surface-elevated)] px-2.5 py-1.5">
            <p className="min-w-0 flex-1 break-words text-[11px] text-[var(--danger)]">
              更新异常：{formatProxyError(sub.lastError)}
            </p>
            {sub.hasRemoteUrl ? (
              <Button
                size="sm"
                variant="secondary"
                disabled={cardBusy}
                aria-label={`重试刷新订阅 ${sub.name}`}
                onClick={() => onRefreshSubscription(sub.id)}
              >
                <RefreshCw className={cn('size-3', isRefreshing && 'animate-spin')} />
                <span>重试</span>
              </Button>
            ) : null}
          </div>
        ) : null}
      </Card>
    </li>
  );
}
