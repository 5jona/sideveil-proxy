/**
 * Strategy groups and proxy nodes tab supporting horizontal group chips, effective chain display,
 * direct-mode warning, nested sub-group drill-down, quick node locator, and concurrent probing.
 */

import { Button, EmptyState, type FilterChipOption, FilterChips, StatusBanner } from '@gojona/ui';
import { Network, Play, Search } from 'lucide-react';
import { useCallback, useMemo, useRef, useState } from 'react';
import { filterNodes, resolveEffectiveChain, sortNodesByDelay } from '../nodeState.ts';
import type { ProxyGroupView, ProxyMode } from '../types.ts';
import { NodeRowCard } from './NodeRowCard.tsx';
import { NodesToolbarCard } from './NodesToolbarCard.tsx';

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
  onChangeProxyMode?: (mode: ProxyMode) => void;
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
  onChangeProxyMode,
  onGoToImport,
  onStartProxy,
}: NodesTabProps) {
  const [localSortByDelay, setLocalSortByDelay] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [hideUnavailable, setHideUnavailable] = useState(false);
  const listRef = useRef<HTMLUListElement | null>(null);

  const sortByDelay = controlledSortByDelay ?? localSortByDelay;
  const handleToggleSort = () => {
    if (onToggleSortByDelay) {
      onToggleSortByDelay();
    } else {
      setLocalSortByDelay((prev) => !prev);
    }
  };

  const groupMap = useMemo(() => new Map(groups.map((g) => [g.name, g])), [groups]);

  const activeGroup = useMemo(() => {
    if (groups.length === 0) return null;
    return groups.find((item) => item.name === selectedGroupName) ?? groups[0];
  }, [groups, selectedGroupName]);

  const effectiveChain = useMemo(
    () => (activeGroup ? resolveEffectiveChain(groups, activeGroup.name) : []),
    [activeGroup, groups],
  );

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

  const handleLocateSelected = useCallback(() => {
    const targetEl = listRef.current?.querySelector<HTMLElement>('[data-selected-node="true"]');
    targetEl?.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
  }, []);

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

      {proxyMode === 'direct' ? (
        <StatusBanner
          tone="warning"
          title="当前处于「直连」模式"
          description="全部网络请求均直接连接而不经过下方任何代理节点；日常代理请切回「规则」模式。"
          action={
            onChangeProxyMode ? (
              <Button
                size="sm"
                variant="secondary"
                aria-label="切回规则分流模式"
                onClick={() => onChangeProxyMode('rule')}
              >
                切回规则
              </Button>
            ) : undefined
          }
        />
      ) : proxyMode === 'global' ? (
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

      <NodesToolbarCard
        activeGroup={activeGroup}
        effectiveChain={effectiveChain}
        displayedCount={displayedNodes.length}
        hasFilter={hasFilter}
        running={running}
        isLive={isLive}
        isGroupTesting={isGroupTesting}
        searchQuery={searchQuery}
        sortByDelay={sortByDelay}
        hideUnavailable={hideUnavailable}
        onChangeSearch={setSearchQuery}
        onToggleSort={handleToggleSort}
        onToggleHideUnavailable={() => setHideUnavailable((prev) => !prev)}
        onTestGroupDelay={onTestGroupDelay}
        onLocateSelected={handleLocateSelected}
      />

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
        <ul
          ref={listRef}
          className="flex flex-col gap-1.5"
          aria-label={`${activeGroup.name} 节点列表`}
        >
          {displayedNodes.map((node) => {
            const nodeTesting =
              isGroupTesting ||
              (testingNodes ? testingNodes.has(node.name) : testingNode === node.name);
            const targetSubGroup = groupMap.get(node.name);
            return (
              <NodeRowCard
                key={node.name}
                groupName={activeGroup.name}
                node={node}
                isSelected={activeGroup.selected === node.name}
                selectable={activeGroup.selectable}
                live={isLive}
                isTesting={nodeTesting}
                subGroupSelected={targetSubGroup ? targetSubGroup.selected || '未选择' : null}
                onSelectNode={onSelectNode}
                onTestNodeDelay={onTestNodeDelay}
                onJumpToGroup={targetSubGroup ? onSelectGroup : undefined}
              />
            );
          })}
        </ul>
      )}
    </div>
  );
}
