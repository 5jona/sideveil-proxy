/**
 * Memoized proxy node row card displaying selection state, protocol badge, latency badge,
 * and an individual delay-probe trigger button.
 */

import { Badge, Button, cn } from '@gojona/ui';
import { Check, Gauge } from 'lucide-react';
import { memo } from 'react';
import { delayTone } from '../formatters.ts';
import { isNodeUnavailable } from '../nodeState.ts';
import { formatProtocolBadge } from '../protocolBadges.ts';
import type { ProxyNodeView } from '../types.ts';

/** Props for {@link NodeRowCard}. */
export interface NodeRowCardProps {
  groupName: string;
  node: ProxyNodeView;
  isSelected: boolean;
  selectable: boolean;
  live: boolean;
  isTesting: boolean;
  onSelectNode: (groupName: string, nodeName: string) => void;
  onTestNodeDelay: (nodeName: string) => void;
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
  onSelectNode,
  onTestNodeDelay,
}: NodeRowCardProps) {
  const isTimeout = isNodeUnavailable(node);
  const tone = !live || isTesting || isTimeout ? 'neutral' : delayTone(node.delayMs);
  const delayText = !live
    ? '待启动'
    : isTesting
      ? '测速中'
      : isTimeout
        ? '超时'
        : node.delayMs != null
          ? `${node.delayMs} ms`
          : '未测速';

  return (
    <li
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
        onClick={() => {
          if (selectable) {
            onSelectNode(groupName, node.name);
          }
        }}
        aria-pressed={isSelected}
        className={cn(
          'flex w-full items-start gap-2 rounded-t-[var(--radius-card)] px-3 pt-2 pb-1 text-left focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--accent)]',
          selectable ? 'cursor-pointer' : 'cursor-default',
        )}
      >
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
        <span className="min-w-0 flex-1 break-all line-clamp-2 text-xs font-semibold leading-snug text-[var(--text-primary)]">
          {node.name}
        </span>
      </button>

      <div className="flex items-center justify-between gap-2 pb-1.5 pr-3 pl-9">
        <Badge variant="neutral">{formatProtocolBadge(node.protocol)}</Badge>
        <div className="flex shrink-0 items-center gap-1.5">
          <Badge variant={tone} className="tabular-nums">
            {delayText}
          </Badge>
          <Button
            size="icon-sm"
            variant="ghost"
            disabled={!live || isTesting}
            aria-label={`测试节点 ${node.name} 延迟`}
            onClick={() => onTestNodeDelay(node.name)}
          >
            <Gauge className={cn('size-3.5', isTesting && 'animate-spin')} />
          </Button>
        </div>
      </div>
    </li>
  );
});
