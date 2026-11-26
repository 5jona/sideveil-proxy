/**
 * Subscriptions management tab composing the import sheet, profile cards, and auto-update schedule.
 */

import { Badge, Card, EmptyState, SegmentedControl } from '@gojona/ui';
import { Rss } from 'lucide-react';
import { useMemo } from 'react';
import { buildAutoUpdateOptions } from '../subscriptionHelpers.ts';
import type {
  SubscriptionImportParams,
  SubscriptionSummary,
  UpdateSubscriptionParams,
} from '../types.ts';
import { SubscriptionCard } from './SubscriptionCard.tsx';
import { SubscriptionImportCard } from './SubscriptionImportCard.tsx';

/** Props for {@link SubscriptionsTab}. */
export interface SubscriptionsTabProps {
  subscriptions: SubscriptionSummary[];
  activeId: string | null;
  autoUpdateHours: number;
  refreshingId: string | null;
  updatingId?: string | null;
  selectingId?: string | null;
  deletingId?: string | null;
  importing: boolean;
  openImportSignal?: number;
  onImportSubscription: (params: SubscriptionImportParams) => Promise<void> | void;
  onUpdateSubscription: (params: UpdateSubscriptionParams) => Promise<void> | void;
  onSelectSubscription: (id: string) => void;
  onRefreshSubscription: (id: string) => void;
  onDeleteSubscription: (id: string) => void;
  onChangeAutoUpdate: (hours: number) => void;
}

/**
 * Subscriptions tab view allowing users to import, edit, switch, refresh, delete, and schedule
 * ClashMeta / Base64 subscription profiles.
 */
export function SubscriptionsTab({
  subscriptions,
  activeId,
  autoUpdateHours,
  refreshingId,
  updatingId = null,
  selectingId = null,
  deletingId = null,
  importing,
  openImportSignal,
  onImportSubscription,
  onUpdateSubscription,
  onSelectSubscription,
  onRefreshSubscription,
  onDeleteSubscription,
  onChangeAutoUpdate,
}: SubscriptionsTabProps) {
  const autoUpdateOptions = useMemo(
    () => buildAutoUpdateOptions(autoUpdateHours),
    [autoUpdateHours],
  );
  const normalizedHours =
    Number.isFinite(autoUpdateHours) && autoUpdateHours > 0 ? Math.round(autoUpdateHours) : 0;

  return (
    <div className="flex flex-col gap-2.5">
      <SubscriptionImportCard
        importing={importing}
        openImportSignal={openImportSignal}
        onImportSubscription={onImportSubscription}
      />

      {subscriptions.length === 0 ? (
        <EmptyState
          icon={<Rss className="size-5" />}
          title="暂无订阅配置"
          description="点击上方「新增」导入 Clash YAML 订阅链接或 Base64 节点列表。"
        />
      ) : (
        <ul className="pochita-adaptive-grid" aria-label="订阅配置列表">
          {subscriptions.map((sub) => (
            <SubscriptionCard
              key={sub.id}
              subscription={sub}
              isActive={sub.id === activeId}
              isRefreshing={refreshingId === sub.id}
              isUpdating={updatingId === sub.id}
              isSelecting={selectingId === sub.id}
              isDeleting={deletingId === sub.id}
              onSelectSubscription={onSelectSubscription}
              onRefreshSubscription={onRefreshSubscription}
              onUpdateSubscription={onUpdateSubscription}
              onDeleteSubscription={onDeleteSubscription}
            />
          ))}
        </ul>
      )}

      <Card className="flex flex-col gap-2 p-3">
        <div className="flex items-center justify-between gap-2">
          <span className="text-xs font-semibold text-[var(--text-primary)]">定时自动更新</span>
          <Badge variant={normalizedHours > 0 ? 'accent' : 'neutral'}>
            {normalizedHours > 0 ? `每 ${normalizedHours} 小时` : '已关闭'}
          </Badge>
        </div>
        <SegmentedControl
          options={autoUpdateOptions}
          value={String(normalizedHours)}
          onValueChange={(val) => onChangeAutoUpdate(Number(val))}
          size="sm"
          fullWidth
          ariaLabel="定时自动更新间隔"
        />
      </Card>
    </div>
  );
}
