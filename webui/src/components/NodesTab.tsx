/**
 * Strategy groups and proxy nodes tab supporting horizontal group chips, delay sorting,
 * offline preview banner, and concurrent single-node or full-group latency probing.
 */

import {
  Badge,
  Button,
  Card,
  EmptyState,
  type FilterChipOption,
  FilterChips,
  StatusBanner,
} from '@pochita/ui';
import { ArrowUpDown, Network, Play, Zap } from 'lucide-react';
import { useMemo, useState } from 'react';
import { sortNodesByDelay } from '../nodeState.ts';
import type { ProxyGroupView } from '../types.ts';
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
 * Renders the strategy group selector, group summary toolbar, and node list cards.
 */
export function NodesTab({
  groups,
  hasSubscription,
  running,
  live,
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

  const displayedNodes = useMemo(
    () => (activeGroup ? sortNodesByDelay(activeGroup.nodes, isLive && sortByDelay) : []),
    [activeGroup, isLive, sortByDelay],
  );

  if (!hasSubscription && groups.length === 0) {
    return (
      <EmptyState
        icon={<Network className="size-5" />}
        title="暂无策略组与节点"
        description="导入 ClashMeta 订阅后即可浏览与切换代理节点。"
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

  return (
    <div className="flex flex-col gap-2.5">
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

      <FilterChips
        options={chipOptions}
        selected={activeGroup.name}
        onChange={onSelectGroup}
        ariaLabel="策略组切换"
      />

      {running ? (
        <Card className="flex flex-col gap-2 px-3 py-2">
          <div className="flex min-w-0 items-center gap-1.5">
            <Badge variant={activeGroup.selectable ? 'accent' : 'neutral'}>{groupModeLabel}</Badge>
            <span className="min-w-0 flex-1 truncate text-xs font-medium text-[var(--text-primary)]">
              当前：{activeGroup.selected || '未选择'}
            </span>
          </div>

          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] text-[var(--text-secondary)]">
              共 {activeGroup.nodes.length} 个节点
            </span>
            <div className="flex shrink-0 items-center gap-1.5">
              <Button
                size="sm"
                variant={sortByDelay ? 'pill' : 'secondary'}
                aria-pressed={sortByDelay}
                aria-label={sortByDelay ? '恢复节点原序' : '按延迟从低到高排序'}
                onClick={handleToggleSort}
              >
                <ArrowUpDown className="size-3.5" />
                <span>{sortByDelay ? '原序' : '按延迟'}</span>
              </Button>
              <Button
                size="sm"
                variant="pill"
                disabled={!isLive || isGroupTesting}
                onClick={() => onTestGroupDelay(activeGroup.name)}
              >
                <Zap className="size-3.5" />
                <span>{isGroupTesting ? '测速中...' : '整组测速'}</span>
              </Button>
            </div>
          </div>
        </Card>
      ) : (
        <Card className="flex items-center gap-1.5 px-3 py-2">
          <Badge variant={activeGroup.selectable ? 'accent' : 'neutral'}>{groupModeLabel}</Badge>
          <span className="min-w-0 flex-1 truncate text-xs font-medium text-[var(--text-primary)]">
            当前：{activeGroup.selected || '未选择'}
          </span>
        </Card>
      )}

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
    </div>
  );
}
