/**
 * Memoized proxy node row card displaying selection state, protocol badge, nested sub-group
 * quick-jump affordance, distinct timeout/untested latency badges, and single-node delay trigger.
 */

import { Badge, Button, cn } from '@gojona/ui';
import { Check, ChevronRight, Gauge } from 'lucide-react';
import { memo, useCallback } from 'react';
import { delayTone } from '../formatters.ts';
import { isNodeUnavailable } from '../nodeState.ts';
import { formatProtocolBadge, isBuiltinActionProtocol } from '../protocolBadges.ts';
import type { ProxyNodeView } from '../types.ts';

/** Props for {@link NodeRowCard}. */
export interface NodeRowCardProps {
  groupName: string;
  node: ProxyNodeView;
  isSelected: boolean;
  selectable: boolean;
  live: boolean;
  isTesting: boolean;
  subGroupSelected?: string | null;
  onSelectNode: (groupName: string, nodeName: string) => void;
  onTestNodeDelay: (nodeName: string) => void;
  onJumpToGroup?: (groupName: string) => void;
}

/**
 * Memoized 344dp node card avoiding unnecessary re-renders when sibling nodes update latency.
 */
export const NodeRowCard = memo(function NodeRowCard({
  groupName,
  node,
  isSelected,
  selectable,
  live,
  isTesting,
  subGroupSelected = null,
  onSelectNode,
  onTestNodeDelay,
  onJumpToGroup,
}: NodeRowCardProps) {
  const isBuiltin = isBuiltinActionProtocol(node.protocol);
  const isTimeout = isNodeUnavailable(node);
  const tone =
    !live || isTesting || isBuiltin ? 'neutral' : isTimeout ? 'danger' : delayTone(node.delayMs);

  const delayText = isBuiltin
    ? '内置规则'
    : !live
      ? '待启动'
      : isTesting
        ? '测速中'
        : isTimeout
          ? '超时'
          : node.delayMs != null
            ? `${node.delayMs} ms`
            : '未测速';

  const canJumpSubGroup = subGroupSelected !== null && Boolean(onJumpToGroup);

  const handleSelectClick = useCallback(() => {
    if (selectable) {
      onSelectNode(groupName, node.name);
    }
  }, [groupName, node.name, onSelectNode, selectable]);

  const handleJumpClick = useCallback(() => {
    onJumpToGroup?.(node.name);
  }, [node.name, onJumpToGroup]);

  const handleTestClick = useCallback(() => {
    onTestNodeDelay(node.name);
  }, [node.name, onTestNodeDelay]);

  return (
    <li
      data-selected-node={isSelected ? 'true' : undefined}
      className={cn(
        'proxy-node-item flex flex-col rounded-[var(--radius-card)] border',
        isSelected
          ? 'border-[color-mix(in_oklab,var(--accent)_45%,transparent)] bg-[var(--accent-soft)]'
          : 'border-[var(--border-hairline)] bg-[var(--surface-card)]',
      )}
    >
      <button
        type="button"
        disabled={!selectable}
        onClick={handleSelectClick}
        aria-pressed={isSelected}
        aria-label={
          selectable
            ? `选择节点 ${node.name}`
            : `${node.name}（${isSelected ? '当前自动优选生效节点' : '自动管理组节点'}）`
        }
        className={cn(
          'flex w-full items-start gap-2 rounded-t-[var(--radius-card)] px-3 pt-2 pb-1 text-left focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--accent)]',
          selectable ? 'cursor-pointer' : 'cursor-default',
        )}
      >
        {selectable || isSelected ? (
          <span
            className={cn(
              'mt-0.5 flex size-4 shrink-0 items-center justify-center rounded-full border',
              isSelected
                ? 'border-[var(--accent)] bg-[var(--accent)] text-[var(--accent-fg)]'
                : 'border-[var(--border-hairline)] bg-[var(--surface-elevated)] text-transparent',
            )}
            aria-hidden="true"
          >
            <Check className="size-2.5" />
          </span>
        ) : (
          <span
            className="mt-1.5 ml-1 mr-1 size-2 shrink-0 rounded-full bg-[var(--border-hairline)]"
            aria-hidden="true"
          />
        )}
        <span className="min-w-0 flex-1 break-words line-clamp-2 text-xs font-semibold leading-snug text-[var(--text-primary)]">
          {node.name}
        </span>
      </button>

      <div className="flex items-center justify-between gap-2 pb-1.5 pr-3 pl-9">
        <div className="flex min-w-0 flex-1 items-center gap-1.5">
          <Badge variant="neutral">{formatProtocolBadge(node.protocol)}</Badge>
          {subGroupSelected ? (
            <span className="min-w-0 truncate text-[11px] text-[var(--text-secondary)]">
              → {subGroupSelected}
            </span>
          ) : null}
        </div>

        <div className="flex shrink-0 items-center gap-1">
          {canJumpSubGroup && onJumpToGroup ? (
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label={`进入子策略组 ${node.name}`}
              title={`查看分组 ${node.name}`}
              onClick={handleJumpClick}
            >
              <ChevronRight className="size-3.5" />
            </Button>
          ) : null}
          <Badge variant={tone} className="tabular-nums">
            {delayText}
          </Badge>
          {!isBuiltin ? (
            <Button
              size="icon-sm"
              variant="ghost"
              disabled={!live || isTesting}
              aria-label={`测试节点 ${node.name} 延迟`}
              onClick={handleTestClick}
            >
              <Gauge className={cn('size-3.5', isTesting && 'animate-spin')} />
            </Button>
          ) : null}
        </div>
      </div>
    </li>
  );
});
