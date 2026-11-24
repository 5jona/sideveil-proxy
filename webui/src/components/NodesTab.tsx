/**
 * Strategy groups and proxy nodes tab supporting horizontal group chips, instant node search,
 * hide-unavailable filtering, delay sorting, global-mode hint, and concurrent latency probing.
 */

import {
  Badge,
  Button,
  Card,
  EmptyState,
  type FilterChipOption,
  FilterChips,
  Input,
  StatusBanner,
} from '@gojona/ui';
import { ArrowUpDown, EyeOff, Network, Play, Search, X, Zap } from 'lucide-react';
import { useMemo, useState } from 'react';
import { filterNodes, sortNodesByDelay } from '../nodeState.ts';
import type { ProxyGroupView, ProxyMode } from '../types.ts';
import { NodeRowCard } from './NodeRowCard.tsx';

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

/** Props for {@link NodesTab}. */
export interface NodesTabProps {
  groups: ProxyGroupView[];
  hasSubscription: boolean;
  running: boolean;
  live: boolean;
  proxyMode: ProxyMode;
  busy?: boolean;
  selectedGroupName: string | null;
  sortByDelay?: boolean;
  onToggleSortByDelay?: () => void;
  testingNode?: string | null;
  testingNodes?: ReadonlySet<string>;
  testingGroup: string | null;
  onSelectGroup: (groupName: string) => void;
  onSelectNode: (groupName: string, nodeName: string) => void;
  onTestNodeDelay: (nodeName: string) => void;
  onTestGroupDelay: (groupName: string) => void;
  onGoToImport: () => void;
  onStartProxy: () => void;
}

/**
 * Renders the strategy group selector, node search & filter toolbar, and node list cards.
 */
export function NodesTab({
  groups,
  hasSubscription,
  running,
  live,
  proxyMode,
  busy = false,
  selectedGroupName,
  sortByDelay: controlledSortByDelay,
  onToggleSortByDelay,
  testingNode,
  testingNodes,
  testingGroup,
  onSelectGroup,
  onSelectNode,
  onTestNodeDelay,
  onTestGroupDelay,
  onGoToImport,
  onStartProxy,
}: NodesTabProps) {
  const [localSortByDelay, setLocalSortByDelay] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [hideUnavailable, setHideUnavailable] = useState(false);

  const sortByDelay = controlledSortByDelay ?? localSortByDelay;
  const handleToggleSort = () => {
    if (onToggleSortByDelay) {
      onToggleSortByDelay();
    } else {
      setLocalSortByDelay((prev) => !prev);
    }
  };

  const activeGroup = useMemo(() => {
    if (groups.length === 0) return null;
    return groups.find((item) => item.name === selectedGroupName) ?? groups[0];
  }, [groups, selectedGroupName]);

  const chipOptions = useMemo<FilterChipOption<string>[]>(
    () =>
      groups.map((group) => ({
        value: group.name,
        label: group.name,
        count: group.nodes.length,
      })),
    [groups],
  );

  const isLive = running && live;

  const displayedNodes = useMemo(() => {
    if (!activeGroup) return [];
    const filtered = filterNodes(activeGroup.nodes, searchQuery, hideUnavailable, isLive);
    return sortNodesByDelay(filtered, isLive && sortByDelay);
  }, [activeGroup, hideUnavailable, isLive, searchQuery, sortByDelay]);

  if (!hasSubscription && groups.length === 0) {
    return (
      <EmptyState
        icon={<Network className="size-5" />}
        title="暂无策略组与节点"
        description="导入 ClashMeta 或 Base64 订阅后即可浏览与切换代理节点。"
        action={
          <Button size="sm" variant="pill" onClick={onGoToImport}>
            前往导入订阅
          </Button>
        }
      />
    );
  }

  if (hasSubscription && !running && groups.length === 0) {
    return (
      <EmptyState
        icon={<Network className="size-5" />}
        title="订阅已就绪，代理尚未启动"
        description="启动代理内核后即可加载完整策略组并开始测速与接管流量。"
        action={
          <Button size="sm" variant="pill" disabled={busy} onClick={onStartProxy}>
            <Play className="size-3.5" />
            <span>立即启动代理</span>
          </Button>
        }
      />
    );
  }

  if (!activeGroup) {
    return (
      <EmptyState
        icon={<Network className="size-5" />}
        title="正在同步策略组与节点"
        description="代理内核已启动，节点列表即将刷新完成。"
      />
    );
  }

  const isGroupTesting = testingGroup === activeGroup.name;
  const groupModeLabel = formatGroupModeLabel(activeGroup);
  const hasFilter = searchQuery.trim().length > 0 || (isLive && hideUnavailable);

  return (
    <div className="flex flex-col gap-2">
      {hasSubscription && !running ? (
        <StatusBanner
          tone="info"
          title="代理未启动 · 离线节点预览"
          description="可先浏览与预选节点，启动后即可测速与接管流量"
          action={
            <Button size="sm" variant="pill" disabled={busy} onClick={onStartProxy}>
              立即启动
            </Button>
          }
        />
      ) : null}

      {proxyMode === 'global' ? (
        <StatusBanner
          tone="info"
          title="全局代理模式生效中"
          description="全部流量将优先走 GLOBAL 策略组选定节点，已自动定位全局组。"
        />
      ) : null}

      <FilterChips
        options={chipOptions}
        selected={activeGroup.name}
        onChange={onSelectGroup}
        ariaLabel="策略组切换"
      />

      <Card className="flex flex-col gap-2 px-3 py-2">
        <div className="flex min-w-0 items-center gap-1.5">
          <Badge variant={activeGroup.selectable ? 'accent' : 'neutral'}>{groupModeLabel}</Badge>
          <span className="min-w-0 flex-1 truncate text-xs font-medium text-[var(--text-primary)]">
            当前：{activeGroup.selected || '未选择'}
          </span>
          <span className="shrink-0 text-[11px] text-[var(--text-secondary)] tabular-nums">
            {hasFilter
              ? `${displayedNodes.length}/${activeGroup.nodes.length}`
              : `${activeGroup.nodes.length} 节点`}
          </span>
        </div>

        <div className="relative flex items-center">
          <Search
            className="pointer-events-none absolute left-2.5 size-3.5 text-[var(--text-secondary)]"
            aria-hidden="true"
          />
          <Input
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="搜索节点或协议（如 香港 / JP / VLESS / Hy2）"
            aria-label="搜索节点名称或协议"
            className="pl-8 pr-8"
          />
          {searchQuery.length > 0 ? (
            <button
              type="button"
              onClick={() => setSearchQuery('')}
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
                onClick={handleToggleSort}
              >
                <ArrowUpDown className="size-3" />
                <span>{sortByDelay ? '原序' : '按延迟'}</span>
              </Button>
              <Button
                size="sm"
                variant={hideUnavailable ? 'pill' : 'secondary'}
                aria-pressed={hideUnavailable}
                aria-label={hideUnavailable ? '显示超时或不可用节点' : '隐藏超时与不可用节点'}
                onClick={() => setHideUnavailable((prev) => !prev)}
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

      {displayedNodes.length === 0 ? (
        <EmptyState
          icon={<Search className="size-5" />}
          title="未匹配到符合条件的节点"
          description="可尝试更换关键词或关闭「隐藏超时」筛选。"
          action={
            <Button
              size="sm"
              variant="secondary"
              onClick={() => {
                setSearchQuery('');
                setHideUnavailable(false);
              }}
            >
              清除筛选条件
            </Button>
          }
        />
      ) : (
        <ul className="flex flex-col gap-1.5" aria-label={`${activeGroup.name} 节点列表`}>
          {displayedNodes.map((node) => {
            const nodeTesting =
              isGroupTesting ||
              (testingNodes ? testingNodes.has(node.name) : testingNode === node.name);
            return (
              <NodeRowCard
                key={node.name}
                groupName={activeGroup.name}
                node={node}
                isSelected={activeGroup.selected === node.name}
                selectable={activeGroup.selectable}
                live={isLive}
                isTesting={nodeTesting}
                onSelectNode={onSelectNode}
                onTestNodeDelay={onTestNodeDelay}
              />
            );
          })}
        </ul>
      )}
    </div>
  );
}
