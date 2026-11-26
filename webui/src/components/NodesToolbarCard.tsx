/**
 * Strategy group summary, effective selection chain locator, instant search input,
 * and delay sort / filter / full-group probe toolbar card for `NodesTab`.
 */

import { Badge, Button, Card, cn, Input } from '@gojona/ui';
import { ArrowUpDown, Crosshair, EyeOff, Search, X, Zap } from 'lucide-react';
import { type ChangeEvent, memo, useCallback } from 'react';
import type { ProxyGroupView } from '../types.ts';

function formatGroupModeLabel(group: ProxyGroupView): string {
  const normalized = group.groupType
    .trim()
    .toLowerCase()
    .replace(/[\s_-]+/g, '');
  if (normalized === 'urltest') return '自动测速';
  if (normalized === 'fallback') return '故障转移';
  if (normalized === 'loadbalance') return '负载均衡';
  if (normalized === 'relay') return '链式代理';
  return group.selectable ? '手动选择' : group.groupType;
}

/** Props for {@link NodesToolbarCard}. */
export interface NodesToolbarCardProps {
  compact?: boolean;
  activeGroup: ProxyGroupView;
  effectiveChain: readonly string[];
  displayedCount: number;
  hasFilter: boolean;
  running: boolean;
  isLive: boolean;
  isGroupTesting: boolean;
  searchQuery: string;
  sortByDelay: boolean;
  hideUnavailable: boolean;
  onChangeSearch: (value: string) => void;
  onToggleSort: () => void;
  onToggleHideUnavailable: () => void;
  onTestGroupDelay: (groupName: string) => void;
  onLocateSelected: () => void;
}

/**
 * Renders the compact group status header, node search box, and probe controls.
 * In `compact` SideVeil drawer mode, search and quick actions share a single non-wrapping row
 * so the first node cards stay visible above the fold.
 */
export const NodesToolbarCard = memo(function NodesToolbarCard({
  compact = false,
  activeGroup,
  effectiveChain,
  displayedCount,
  hasFilter,
  running,
  isLive,
  isGroupTesting,
  searchQuery,
  sortByDelay,
  hideUnavailable,
  onChangeSearch,
  onToggleSort,
  onToggleHideUnavailable,
  onTestGroupDelay,
  onLocateSelected,
}: NodesToolbarCardProps) {
  const groupModeLabel = formatGroupModeLabel(activeGroup);
  const chainLabel =
    effectiveChain.length > 0 ? effectiveChain.join(' → ') : activeGroup.selected || '未选择';

  const handleSearchInputChange = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => onChangeSearch(e.target.value),
    [onChangeSearch],
  );
  const handleClearSearch = useCallback(() => onChangeSearch(''), [onChangeSearch]);
  const handleTestGroupClick = useCallback(
    () => onTestGroupDelay(activeGroup.name),
    [activeGroup.name, onTestGroupDelay],
  );

  return (
    <Card className={cn('flex flex-col', compact ? 'gap-1.5 px-2.5 py-2' : 'gap-2 px-3 py-2.5')}>
      <div className="flex min-w-0 items-center gap-1.5">
        <Badge variant={activeGroup.selectable ? 'accent' : 'neutral'} className="shrink-0">
          {groupModeLabel}
        </Badge>
        <button
          type="button"
          onClick={onLocateSelected}
          aria-label={`定位当前生效节点 ${chainLabel}`}
          title={`点击定位：${chainLabel}`}
          className="inline-flex min-w-0 flex-1 cursor-pointer items-center gap-1 rounded px-1 py-0.5 text-left text-xs font-medium text-[var(--text-primary)] hover:bg-[var(--surface-elevated)] focus-visible:outline-2 focus-visible:outline-[var(--accent)]"
        >
          <span className="min-w-0 flex-1 truncate">当前：{chainLabel}</span>
          <Crosshair className="size-3 shrink-0 text-[var(--text-secondary)]" aria-hidden="true" />
        </button>
        <span className="shrink-0 text-[11px] text-[var(--text-secondary)] tabular-nums">
          {hasFilter
            ? `${displayedCount}/${activeGroup.nodes.length}`
            : `${activeGroup.nodes.length} 节点`}
        </span>
      </div>

      {!activeGroup.selectable && !compact ? (
        <p className="text-[11px] leading-snug text-[var(--text-secondary)]">
          该分组会自动选择最低延迟节点，点击「整组测速」可立即重新评估。
        </p>
      ) : null}

      {compact ? (
        <div className="flex min-w-0 flex-nowrap items-center gap-1">
          <div className="relative flex min-w-0 flex-1 items-center">
            <Search
              className="pointer-events-none absolute left-2 size-3.5 text-[var(--text-secondary)]"
              aria-hidden="true"
            />
            <Input
              value={searchQuery}
              onChange={handleSearchInputChange}
              placeholder="搜节点 / 协议"
              aria-label="搜索节点名称或协议"
              className="h-8 pl-7 pr-6 text-xs"
            />
            {searchQuery.length > 0 ? (
              <button
                type="button"
                onClick={handleClearSearch}
                aria-label="清除节点搜索"
                className="absolute right-1.5 flex size-5 cursor-pointer items-center justify-center rounded-full text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              >
                <X className="size-3" />
              </button>
            ) : null}
          </div>

          {running ? (
            <div className="flex shrink-0 flex-nowrap items-center gap-1">
              <Button
                size="icon-sm"
                variant={sortByDelay ? 'pill' : 'secondary'}
                aria-pressed={sortByDelay}
                aria-label={sortByDelay ? '恢复节点原序' : '按延迟从低到高排序'}
                title={sortByDelay ? '恢复默认排序' : '按延迟排序'}
                onClick={onToggleSort}
              >
                <ArrowUpDown className="size-3.5" />
              </Button>
              <Button
                size="icon-sm"
                variant={hideUnavailable ? 'pill' : 'secondary'}
                aria-pressed={hideUnavailable}
                aria-label={hideUnavailable ? '显示超时或不可用节点' : '隐藏超时与不可用节点'}
                title={hideUnavailable ? '显示超时节点' : '隐藏超时节点'}
                onClick={onToggleHideUnavailable}
              >
                <EyeOff className="size-3.5" />
              </Button>
              <Button
                size="sm"
                variant="pill"
                className="h-8 shrink-0 whitespace-nowrap px-2"
                disabled={!isLive || isGroupTesting}
                aria-label={`对策略组 ${activeGroup.name} 执行整组测速`}
                onClick={handleTestGroupClick}
              >
                <Zap className="size-3" />
                <span>{isGroupTesting ? '测速中' : '测速'}</span>
              </Button>
            </div>
          ) : null}
        </div>
      ) : (
        <>
          <div className="relative flex items-center">
            <Search
              className="pointer-events-none absolute left-2.5 size-3.5 text-[var(--text-secondary)]"
              aria-hidden="true"
            />
            <Input
              value={searchQuery}
              onChange={handleSearchInputChange}
              placeholder="搜索地区、名称或协议（如 香港 / JP / Hy2）"
              aria-label="搜索节点名称或协议"
              className="pl-8 pr-8"
            />
            {searchQuery.length > 0 ? (
              <button
                type="button"
                onClick={handleClearSearch}
                aria-label="清除节点搜索"
                className="absolute right-2 flex size-6 cursor-pointer items-center justify-center rounded-full text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              >
                <X className="size-3.5" />
              </button>
            ) : null}
          </div>

          {running ? (
            <div className="flex flex-wrap items-center justify-between gap-1.5">
              <div className="flex flex-wrap items-center gap-1.5">
                <Button
                  size="sm"
                  variant={sortByDelay ? 'pill' : 'secondary'}
                  className="shrink-0 whitespace-nowrap"
                  aria-pressed={sortByDelay}
                  aria-label={sortByDelay ? '恢复节点原序' : '按延迟从低到高排序'}
                  onClick={onToggleSort}
                >
                  <ArrowUpDown className="size-3" />
                  <span>{sortByDelay ? '默认排序' : '按延迟'}</span>
                </Button>
                <Button
                  size="sm"
                  variant={hideUnavailable ? 'pill' : 'secondary'}
                  className="shrink-0 whitespace-nowrap"
                  aria-pressed={hideUnavailable}
                  aria-label={hideUnavailable ? '显示超时或不可用节点' : '隐藏超时与不可用节点'}
                  onClick={onToggleHideUnavailable}
                >
                  <EyeOff className="size-3" />
                  <span>隐藏超时</span>
                </Button>
              </div>
              <Button
                size="sm"
                variant="pill"
                className="shrink-0 whitespace-nowrap"
                disabled={!isLive || isGroupTesting}
                aria-label={`对策略组 ${activeGroup.name} 执行整组测速`}
                onClick={handleTestGroupClick}
              >
                <Zap className="size-3" />
                <span>{isGroupTesting ? '测速中...' : '整组测速'}</span>
              </Button>
            </div>
          ) : null}
        </>
      )}
    </Card>
  );
});
