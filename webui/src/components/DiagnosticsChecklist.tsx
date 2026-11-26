/**
 * Localized diagnostic checklist where healthy items stay compact (1-line) and warning/failed
 * items auto-expand with plain-Chinese fix hints, plus collapsible redacted Mihomo logs.
 */

import { Badge } from '@gojona/ui';
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Terminal,
  XCircle,
} from 'lucide-react';
import { useState } from 'react';
import { localizeDiagnosticItem, redactDiagnosticText } from '../diagnosticsHelpers.ts';
import type { DiagnosticCheckItem, DiagnosticStatus } from '../types.ts';

function statusBadgeSpec(status: DiagnosticStatus): {
  label: string;
  variant: 'success' | 'warning' | 'danger';
} {
  if (status === 'ok') return { label: '正常', variant: 'success' };
  if (status === 'warn') return { label: '注意', variant: 'warning' };
  return { label: '异常', variant: 'danger' };
}

function StatusIcon({ status }: { status: DiagnosticStatus }) {
  if (status === 'ok') {
    return <CheckCircle2 className="size-3.5 shrink-0 text-[var(--success)]" aria-hidden="true" />;
  }
  if (status === 'warn') {
    return <AlertTriangle className="size-3.5 shrink-0 text-[var(--warning)]" aria-hidden="true" />;
  }
  return <XCircle className="size-3.5 shrink-0 text-[var(--danger)]" aria-hidden="true" />;
}

function DiagnosticRow({ item }: { item: DiagnosticCheckItem }) {
  const loc = localizeDiagnosticItem(item);
  const badge = statusBadgeSpec(item.status);
  const [expanded, setExpanded] = useState(item.status !== 'ok');

  return (
    <li className="flex flex-col rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)]">
      <button
        type="button"
        aria-expanded={expanded}
        aria-label={`${loc.title}：${badge.label}，点击${expanded ? '收起' : '展开'}详情`}
        onClick={() => setExpanded((prev) => !prev)}
        className="flex w-full cursor-pointer items-center justify-between gap-2 px-2.5 py-2 text-left"
      >
        <div className="flex min-w-0 flex-1 items-center gap-1.5">
          <StatusIcon status={item.status} />
          <span className="truncate text-xs font-medium text-[var(--text-primary)]">
            {loc.title}
          </span>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {item.latencyMs != null ? (
            <Badge variant="neutral" className="tabular-nums">
              {item.latencyMs} ms
            </Badge>
          ) : null}
          <Badge variant={badge.variant}>{badge.label}</Badge>
          {expanded ? (
            <ChevronUp className="size-3.5 text-[var(--text-secondary)]" aria-hidden="true" />
          ) : (
            <ChevronDown className="size-3.5 text-[var(--text-secondary)]" aria-hidden="true" />
          )}
        </div>
      </button>

      {expanded ? (
        <div className="flex flex-col gap-1 border-t border-[var(--border-hairline)] px-2.5 py-2">
          <p className="break-words text-[11px] leading-snug text-[var(--text-secondary)]">
            {loc.summaryZh}
          </p>
          {loc.hint ? (
            <p className="text-[11px] leading-snug text-[var(--warning)]">建议：{loc.hint}</p>
          ) : null}
          {loc.detailText ? (
            <p className="break-words font-mono text-[10px] leading-snug text-[var(--text-secondary)]">
              {loc.detailText}
            </p>
          ) : null}
        </div>
      ) : null}
    </li>
  );
}

/** Props for {@link DiagnosticsChecklist}. */
export interface DiagnosticsChecklistProps {
  items: readonly DiagnosticCheckItem[];
  coreLogTail?: readonly string[];
  defaultLogsOpen?: boolean;
}

/**
 * Renders the localized diagnostic probe items and collapsible Mihomo runtime log tail.
 */
export function DiagnosticsChecklist({
  items,
  coreLogTail,
  defaultLogsOpen = false,
}: DiagnosticsChecklistProps) {
  const [logsOpen, setLogsOpen] = useState(defaultLogsOpen);
  const logs = coreLogTail?.filter((line) => line.trim().length > 0) ?? [];

  return (
    <div className="flex flex-col gap-2">
      <ul className="flex flex-col gap-1.5" aria-label="系统与网络健康体检列表">
        {items.map((item) => (
          <DiagnosticRow key={item.id} item={item} />
        ))}
      </ul>

      {logs.length > 0 ? (
        <div className="rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)]">
          <button
            type="button"
            aria-expanded={logsOpen}
            aria-label={logsOpen ? '收起内核运行日志摘要' : '展开内核运行日志摘要'}
            onClick={() => setLogsOpen((prev) => !prev)}
            className="flex w-full cursor-pointer items-center justify-between gap-2 px-2.5 py-2 text-left text-[11px] font-medium text-[var(--text-primary)]"
          >
            <span className="inline-flex items-center gap-1.5">
              <Terminal className="size-3.5 text-[var(--accent)]" aria-hidden="true" />
              <span>Mihomo 运行日志（最近 {logs.length} 条，已脱敏）</span>
            </span>
            {logsOpen ? (
              <ChevronUp className="size-3.5 text-[var(--text-secondary)]" />
            ) : (
              <ChevronDown className="size-3.5 text-[var(--text-secondary)]" />
            )}
          </button>
          {logsOpen ? (
            <pre className="max-h-40 overflow-x-auto overflow-y-auto border-t border-[var(--border-hairline)] px-2.5 py-2 font-mono text-[10px] leading-relaxed whitespace-pre-wrap break-words text-[var(--text-secondary)]">
              {logs.map((line) => redactDiagnosticText(line)).join('\n')}
            </pre>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
