/**
 * Strategy groups and proxy nodes tab supporting horizontal group chips, effective chain display,
 * direct-mode warning, nested sub-group drill-down, quick node locator, and concurrent probing.
 */

import { Button, EmptyState, type FilterChipOption, FilterChips, StatusBanner } from '@gojona/ui';
import { Network, Play, Search } from 'lucide-react';
import { memo, useCallback, useDeferredValue, useMemo, useRef, useState } from 'react';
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
  compact?: boolean;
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
  onGoToImport?: () => void;
  onStartProxy: () => void;
}

/**
 * Renders the strategy group selector, node search & filter toolbar, and node list cards.
 */
export const NodesTab = memo(function NodesTab({
  groups,
  hasSubscription,
  running,
  live,
  proxyMode,
  busy = false,
  compact = false,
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
  const deferredSearchQuery = useDeferredValue(searchQuery);
  const [hideUnavailable, setHideUnavailable] = useState(false);
  const listRef = useRef<HTMLUListElement | null>(null);

  const sortByDelay = controlledSortByDelay ?? localSortByDelay;
  const handleToggleSort = useCallback(() => {
    if (onToggleSortByDelay) {
      onToggleSortByDelay();
    } else {
      setLocalSortByDelay((prev) => !prev);
    }
  }, [onToggleSortByDelay]);

  const handleToggleHideUnavailable = useCallback(() => {
    setHideUnavailable((prev) => !prev);
  }, []);

  const handleClearFilter = useCallback(() => {
    setSearchQuery('');
    setHideUnavailable(false);
  }, []);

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
    const filtered = filterNodes(activeGroup.nodes, deferredSearchQuery, hideUnavailable, isLive);
    return sortNodesByDelay(filtered, isLive && sortByDelay);
  }, [activeGroup, deferredSearchQuery, hideUnavailable, isLive, sortByDelay]);

  const handleSwitchToRuleMode = useCallback(() => {
    onChangeProxyMode?.('rule');
  }, [onChangeProxyMode]);

  const handleLocateSelected = useCallback(() => {
    const targetEl = listRef.current?.querySelector<HTMLElement>('[data-selected-node="true"]');
    targetEl?.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
  }, []);

  if (!hasSubscription && groups.length === 0) {
    return (
      <EmptyState
        icon={<Network className="size-5" />}
        title="暂无订阅与节点"
        description={
          onGoToImport
            ? '导入 Clash 或 Base64 订阅链接后即可浏览、测速并切换代理节点。'
            : '请打开 KernelSU 管理器中的「SideVeil 代理管理」导入订阅，即可在此快速切线。'
        }
        action={
          onGoToImport ? (
            <Button size="sm" variant="pill" onClick={onGoToImport}>
              前往导入订阅
            </Button>
          ) : undefined
        }
      />
    );
  }

  if (hasSubscription && !running && groups.length === 0) {
    return (
      <EmptyState
        icon={<Network className="size-5" />}
        title="订阅已就绪，代理尚未开启"
        description="开启代理后即可加载完整策略组并测速切换节点。"
        action={
          <Button size="sm" variant="pill" disabled={busy} onClick={onStartProxy}>
            <Play className="size-3.5" />
            <span>立即开启代理</span>
          </Button>
        }
      />
    );
  }

  if (!activeGroup) {
    return (
      <EmptyState
        icon={<Network className="size-5" />}
        title="正在同步节点列表"
        description="代理已开启，节点信息即将刷新完成。"
      />
    );
  }

  const isGroupTesting = testingGroup === activeGroup.name;
  const hasFilter = deferredSearchQuery.trim().length > 0 || (isLive && hideUnavailable);

  return (
    <div className={compact ? 'flex flex-col gap-1.5' : 'flex flex-col gap-2'}>
      {hasSubscription && !running ? (
        <StatusBanner
          tone="info"
          title="代理未开启 · 离线节点预览"
          description="可先查看或预选节点，开启代理后即可测速并生效"
          action={
            <Button size="sm" variant="pill" disabled={busy} onClick={onStartProxy}>
              立即开启
            </Button>
          }
        />
      ) : null}

      {proxyMode === 'direct' ? (
        <StatusBanner
          tone="warning"
          title="当前处于「直连」模式"
          description="所有网络请求将直接联网而不经过下方节点；日常使用建议切回「规则」模式。"
          action={
            onChangeProxyMode ? (
              <Button
                size="sm"
                variant="secondary"
                aria-label="切回规则分流模式"
                onClick={handleSwitchToRuleMode}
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
          description="所有流量均走 GLOBAL 策略组选中的节点，已自动定位到全局组。"
        />
      ) : null}

      <FilterChips
        options={chipOptions}
        selected={activeGroup.name}
        onChange={onSelectGroup}
        ariaLabel="策略组切换"
      />

      <NodesToolbarCard
        compact={compact}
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
        onToggleHideUnavailable={handleToggleHideUnavailable}
        onTestGroupDelay={onTestGroupDelay}
        onLocateSelected={handleLocateSelected}
      />

      {displayedNodes.length === 0 ? (
        <EmptyState
          icon={<Search className="size-5" />}
          title="未找到匹配的节点"
          description="可尝试更换搜索词或关闭「隐藏超时」筛选。"
          action={
            <Button size="sm" variant="secondary" onClick={handleClearFilter}>
              清除筛选条件
            </Button>
          }
        />
      ) : (
        <ul
          ref={listRef}
          className={
            compact
              ? 'flex flex-col gap-1.5'
              : 'grid grid-cols-1 gap-2 md:grid-cols-2 xl:grid-cols-3'
          }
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
});
