/**
 * Live active Mihomo connections list with instant search filtering, filtered/total counter,
 * total upload/download summary, manual refresh, and 1-tap close-all action.
 */

import { Badge, Button, Card, cn, EmptyState, Input } from '@gojona/ui';
import { ArrowDown, ArrowUp, Cable, RefreshCw, Search, Trash2, X } from 'lucide-react';
import { memo } from 'react';
import { formatBytes } from '../formatters.ts';
import type { ListConnectionsResponse, ProxyConnectionItem } from '../types.ts';

const ConnectionRow = memo(function ConnectionRow({ item }: { item: ProxyConnectionItem }) {
  const networkLabel = item.network.trim().toUpperCase() || 'TCP';
  const chainText = item.chains.length > 0 ? [...item.chains].reverse().join(' → ') : 'DIRECT';

  return (
    <li className="proxy-conn-item flex flex-col gap-1 rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-2.5 py-2">
      <div className="flex items-start justify-between gap-2">
        <span
          className="min-w-0 flex-1 break-words font-mono text-[11px] font-semibold leading-snug text-[var(--text-primary)]"
          title={item.host}
        >
          {item.host}
        </span>
        <Badge variant={networkLabel === 'UDP' ? 'warning' : 'neutral'}>{networkLabel}</Badge>
      </div>

      <div className="flex items-center justify-between gap-2 text-[10px] text-[var(--text-secondary)]">
        <span className="min-w-0 flex-1 truncate" title={`${item.rule} · ${chainText}`}>
          {item.rule || 'MATCH'} · {chainText}
        </span>
        <span className="shrink-0 tabular-nums">
          ↑ {formatBytes(item.upload)} / ↓ {formatBytes(item.download)}
        </span>
      </div>
    </li>
  );
});

/** Props for {@link ConnectionsCard}. */
export interface ConnectionsCardProps {
  running: boolean;
  connections: ListConnectionsResponse | null;
  loading: boolean;
  search: string;
  closing: boolean;
  onChangeSearch: (value: string) => void;
  onRefresh: () => void;
  onCloseAll: () => Promise<void> | void;
}

/**
 * Renders the live active connections card polled while the Activity tab is visible.
 */
export const ConnectionsCard = memo(function ConnectionsCard({
  running,
  connections,
  loading,
  search,
  closing,
  onChangeSearch,
  onRefresh,
  onCloseAll,
}: ConnectionsCardProps) {
  const items = connections?.connections ?? [];
  const totalCount = connections?.totalCount ?? 0;
  const countLabel = !running
    ? '0'
    : items.length < totalCount
      ? `${items.length}/${totalCount}`
      : String(totalCount);

  return (
    <Card className="flex flex-col gap-2.5 p-3">
      <div className="flex items-center justify-between gap-2">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <Cable className="size-4 shrink-0 text-[var(--accent)]" aria-hidden="true" />
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <span className="truncate text-xs font-semibold text-[var(--text-primary)]">
                实时活跃连接
              </span>
              <Badge
                variant={running && totalCount > 0 ? 'accent' : 'neutral'}
                className="tabular-nums"
              >
                {countLabel}
              </Badge>
            </div>
            <div className="mt-0.5 flex items-center gap-2 text-[11px] text-[var(--text-secondary)] tabular-nums">
              <span className="inline-flex items-center gap-0.5">
                <ArrowUp className="size-3 text-[var(--accent)]" aria-hidden="true" />
                {formatBytes(connections?.uploadTotal ?? 0)}
              </span>
              <span className="inline-flex items-center gap-0.5">
                <ArrowDown className="size-3 text-[var(--success)]" aria-hidden="true" />
                {formatBytes(connections?.downloadTotal ?? 0)}
              </span>
            </div>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-1">
          <Button
            size="icon-sm"
            variant="secondary"
            disabled={!running || loading}
            aria-label="刷新活跃连接列表"
            onClick={onRefresh}
          >
            <RefreshCw className={cn('size-3.5', loading && 'animate-spin')} />
          </Button>
          <Button
            size="sm"
            variant="danger"
            disabled={!running || closing || totalCount === 0}
            aria-label="关闭全部活跃连接"
            onClick={() => void onCloseAll()}
          >
            <Trash2 className="size-3" />
            <span>{closing ? '关闭中...' : '关闭全部'}</span>
          </Button>
        </div>
      </div>

      {running ? (
        <div className="relative flex items-center">
          <Search
            className="pointer-events-none absolute left-2.5 size-3.5 text-[var(--text-secondary)]"
            aria-hidden="true"
          />
          <Input
            value={search}
            onChange={(e) => onChangeSearch(e.target.value)}
            placeholder="按域名、规则或出站链筛选连接..."
            aria-label="筛选活跃连接"
            className="pl-8 pr-8"
          />
          {search.length > 0 ? (
            <button
              type="button"
              onClick={() => onChangeSearch('')}
              aria-label="清除连接筛选"
              className="absolute right-2 flex size-5 cursor-pointer items-center justify-center rounded-full text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            >
              <X className="size-3.5" />
            </button>
          ) : null}
        </div>
      ) : null}

      {!running ? (
        <EmptyState
          icon={<Cable className="size-5" />}
          title="代理尚未启动"
          description="启动代理后将自动展示当前活跃 TCP / UDP 连接与路由链路。"
        />
      ) : items.length === 0 ? (
        <EmptyState
          icon={<Cable className="size-5" />}
          title={search.trim() ? '无匹配连接' : '暂无活跃连接'}
          description={
            search.trim()
              ? '请尝试更换筛选关键词或清空搜索框。'
              : '当前没有通过代理内核的活跃会话。'
          }
        />
      ) : (
        <ul className="grid grid-cols-1 gap-1.5 md:grid-cols-2" aria-label="活跃连接列表">
          {items.map((item) => (
            <ConnectionRow key={item.id} item={item} />
          ))}
        </ul>
      )}
    </Card>
  );
});
