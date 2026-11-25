/**
 * Strategy group summary, effective selection chain locator, instant search input,
 * and delay sort / filter / full-group probe toolbar card for `NodesTab`.
 */

import { Badge, Button, Card, Input } from '@gojona/ui';
import { ArrowUpDown, Crosshair, EyeOff, Search, X, Zap } from 'lucide-react';
import type { ProxyGroupView } from '../types.ts';

function formatGroupModeLabel(group: ProxyGroupView): string {
  const normalized = group.groupType
    .trim()
    .toLowerCase()
    .replace(/[\s_-]+/g, '');
  if (normalized === 'urltest') return '自动优选';
  if (normalized === 'fallback') return '故障转移';
  if (normalized === 'loadbalance') return '负载均衡';
  if (normalized === 'relay') return '链式代理';
  return group.selectable ? '手动选择' : group.groupType;
}

/** Props for {@link NodesToolbarCard}. */
export interface NodesToolbarCardProps {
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
 */
export function NodesToolbarCard({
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

  return (
    <Card className="flex flex-col gap-2 px-3 py-2">
      <div className="flex min-w-0 items-center gap-1.5">
        <Badge variant={activeGroup.selectable ? 'accent' : 'neutral'}>{groupModeLabel}</Badge>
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

      {!activeGroup.selectable ? (
        <p className="text-[10px] text-[var(--text-secondary)]">
          该策略组由内核按测速结果自动选路，点击「分组测速」可立即刷新优选节点。
        </p>
      ) : null}

      <div className="relative flex items-center">
        <Search
          className="pointer-events-none absolute left-2.5 size-3.5 text-[var(--text-secondary)]"
          aria-hidden="true"
        />
        <Input
          value={searchQuery}
          onChange={(e) => onChangeSearch(e.target.value)}
          placeholder="搜索节点或协议（如 香港 / JP / VLESS / Hy2）"
          aria-label="搜索节点名称或协议"
          className="pl-8 pr-8"
        />
        {searchQuery.length > 0 ? (
          <button
            type="button"
            onClick={() => onChangeSearch('')}
            aria-label="清除节点搜索"
            className="absolute right-2 flex size-5 cursor-pointer items-center justify-center rounded-full text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
          >
            <X className="size-3.5" />
          </button>
        ) : null}
      </div>

      {running ? (
        <div className="flex items-center justify-between gap-1.5">
          <div className="flex items-center gap-1">
            <Button
              size="sm"
              variant={sortByDelay ? 'pill' : 'secondary'}
              aria-pressed={sortByDelay}
              aria-label={sortByDelay ? '恢复节点原序' : '按延迟从低到高排序'}
              onClick={onToggleSort}
            >
              <ArrowUpDown className="size-3" />
              <span>{sortByDelay ? '原序' : '按延迟'}</span>
            </Button>
            <Button
              size="sm"
              variant={hideUnavailable ? 'pill' : 'secondary'}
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
            disabled={!isLive || isGroupTesting}
            aria-label={`对策略组 ${activeGroup.name} 执行整组测速`}
            onClick={() => onTestGroupDelay(activeGroup.name)}
          >
            <Zap className="size-3" />
            <span>{isGroupTesting ? '测速中...' : '分组测速'}</span>
          </Button>
        </div>
      ) : null}
    </Card>
  );
}
