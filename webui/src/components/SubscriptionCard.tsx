/**
 * Single subscription profile card rendering redacted origin, quota usage, expiry countdown,
 * inline rename/URL edit, error retry action, and CRUD buttons.
 */

import { Badge, Button, Card, cn, Input, ProgressBar } from '@gojona/ui';
import { Check, Pencil, RefreshCw, Save, Trash2, X } from 'lucide-react';
import { useState } from 'react';
import { formatProxyError } from '../errors.ts';
import { formatBytes, formatExpireCountdown, formatExpireDate } from '../formatters.ts';
import type { SubscriptionSummary, UpdateSubscriptionParams } from '../types.ts';

/** Props for {@link SubscriptionCard}. */
export interface SubscriptionCardProps {
  subscription: SubscriptionSummary;
  isActive: boolean;
  isRefreshing: boolean;
  isUpdating?: boolean;
  onSelectSubscription: (id: string) => void;
  onRefreshSubscription: (id: string) => void;
  onUpdateSubscription: (params: UpdateSubscriptionParams) => Promise<void> | void;
  onDeleteSubscription: (id: string) => void;
}

/**
 * Renders a stored subscription card with inline editing, quota progress bar, expiration
 * countdown, error retry, and profile action buttons.
 */
export function SubscriptionCard({
  subscription: sub,
  isActive,
  isRefreshing,
  isUpdating = false,
  onSelectSubscription,
  onRefreshSubscription,
  onUpdateSubscription,
  onDeleteSubscription,
}: SubscriptionCardProps) {
  const [editing, setEditing] = useState(false);
  const [editName, setEditName] = useState(sub.name);
  const [editUrl, setEditUrl] = useState('');
  const [editError, setEditError] = useState<string | null>(null);

  const usedBytes = sub.userInfo ? sub.userInfo.uploadBytes + sub.userInfo.downloadBytes : 0;
  const totalBytes = sub.userInfo?.totalBytes ?? 0;
  const usagePercent =
    totalBytes > 0 ? Math.min(100, Math.round((usedBytes / totalBytes) * 100)) : 0;
  const barTone = usagePercent >= 90 ? 'danger' : usagePercent >= 75 ? 'warning' : 'accent';
  const expireDate = formatExpireDate(sub.userInfo?.expireEpochSecs);
  const countdown = formatExpireCountdown(sub.userInfo?.expireEpochSecs);

  const openEdit = () => {
    setEditName(sub.name);
    setEditUrl('');
    setEditError(null);
    setEditing(true);
  };

  const handleSaveEdit = async () => {
    const trimmedName = editName.trim();
    const trimmedUrl = editUrl.trim();
    if (!trimmedName) {
      setEditError('订阅名称不能为空');
      return;
    }
    const nameChanged = trimmedName !== sub.name;
    const urlProvided = trimmedUrl.length > 0;
    if (!nameChanged && !urlProvided) {
      setEditing(false);
      return;
    }
    setEditError(null);
    try {
      await onUpdateSubscription({
        id: sub.id,
        ...(nameChanged ? { name: trimmedName } : {}),
        ...(urlProvided ? { url: trimmedUrl } : {}),
      });
      setEditing(false);
      setEditUrl('');
    } catch (err) {
      setEditError(formatProxyError(err));
    }
  };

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
              {sub.displayUrl ?? '离线配置'} · {sub.nodeCount} 节点 / {sub.groupCount} 分组
            </p>
          </div>

          <div className="flex shrink-0 items-center gap-1">
            {!isActive ? (
              <Button size="sm" variant="pill" onClick={() => onSelectSubscription(sub.id)}>
                <Check className="size-3.5" />
                <span>启用</span>
              </Button>
            ) : null}
            <Button
              size="icon-sm"
              variant={editing ? 'pill' : 'secondary'}
              disabled={isUpdating}
              aria-label={editing ? `取消编辑订阅 ${sub.name}` : `编辑订阅 ${sub.name}`}
              onClick={() => (editing ? setEditing(false) : openEdit())}
            >
              {editing ? <X className="size-3.5" /> : <Pencil className="size-3.5" />}
            </Button>
            {sub.hasRemoteUrl ? (
              <Button
                size="icon-sm"
                variant="secondary"
                disabled={isRefreshing || isUpdating}
                aria-label={`刷新订阅 ${sub.name}`}
                onClick={() => onRefreshSubscription(sub.id)}
              >
                <RefreshCw className={cn('size-3.5', isRefreshing && 'animate-spin')} />
              </Button>
            ) : null}
            <Button
              size="icon-sm"
              variant="danger"
              disabled={isUpdating}
              aria-label={`删除订阅 ${sub.name}`}
              onClick={() => onDeleteSubscription(sub.id)}
            >
              <Trash2 className="size-3.5" />
            </Button>
          </div>
        </div>

        {editing ? (
          <div className="flex flex-col gap-2 rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] p-2.5">
            <Input
              value={editName}
              disabled={isUpdating}
              placeholder="订阅名称"
              aria-label={`修改订阅 ${sub.name} 名称`}
              onChange={(e) => {
                setEditName(e.target.value);
                if (editError) setEditError(null);
              }}
            />
            <Input
              mono
              value={editUrl}
              disabled={isUpdating}
              placeholder={
                sub.hasRemoteUrl
                  ? '新订阅链接（留空则保持原链接不变）'
                  : '可选：绑定远程订阅链接（https://...）'
              }
              aria-label={`修改订阅 ${sub.name} 远程链接`}
              onChange={(e) => {
                setEditUrl(e.target.value);
                if (editError) setEditError(null);
              }}
            />
            {editError ? (
              <p role="alert" className="text-[11px] text-[var(--danger)]">
                {editError}
              </p>
            ) : null}
            <div className="flex items-center justify-end gap-1.5">
              <Button
                size="sm"
                variant="secondary"
                disabled={isUpdating}
                onClick={() => setEditing(false)}
              >
                取消
              </Button>
              <Button
                size="sm"
                variant="primary"
                disabled={isUpdating || editName.trim().length === 0}
                onClick={() => void handleSaveEdit()}
              >
                <Save className="size-3" />
                <span>{isUpdating ? '保存中...' : '保存修改'}</span>
              </Button>
            </div>
          </div>
        ) : null}

        {sub.userInfo && totalBytes > 0 ? (
          <div className="flex flex-col gap-1">
            <ProgressBar
              size="sm"
              value={usagePercent}
              tone={barTone}
              label={`流量 ${formatBytes(usedBytes)} / ${formatBytes(totalBytes)}`}
              showValue
            />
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
              更新异常：{sub.lastError}
            </p>
            {sub.hasRemoteUrl ? (
              <Button
                size="sm"
                variant="secondary"
                disabled={isRefreshing}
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
