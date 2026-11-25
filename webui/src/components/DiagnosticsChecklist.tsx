/**
 * Localized 6-item diagnostic checklist and collapsible Mihomo `coreLogTail` viewer.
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
    return (
      <CheckCircle2 className="mt-0.5 size-3.5 shrink-0 text-[var(--success)]" aria-hidden="true" />
    );
  }
  if (status === 'warn') {
    return (
      <AlertTriangle
        className="mt-0.5 size-3.5 shrink-0 text-[var(--warning)]"
        aria-hidden="true"
      />
    );
  }
  return <XCircle className="mt-0.5 size-3.5 shrink-0 text-[var(--danger)]" aria-hidden="true" />;
}

function DiagnosticRow({ item }: { item: DiagnosticCheckItem }) {
  const loc = localizeDiagnosticItem(item);
  const badge = statusBadgeSpec(item.status);

  return (
    <li className="flex flex-col gap-1 rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-2.5 py-2">
      <div className="flex items-start justify-between gap-2">
        <div className="flex min-w-0 flex-1 items-start gap-1.5">
          <StatusIcon status={item.status} />
          <div className="min-w-0 flex-1">
            <span className="block truncate text-xs font-medium text-[var(--text-primary)]">
              {loc.title}
            </span>
            <p className="mt-0.5 break-words text-[11px] leading-snug text-[var(--text-secondary)]">
              {loc.summaryZh}
            </p>
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {item.latencyMs != null ? (
            <Badge variant="neutral" className="tabular-nums">
              {item.latencyMs} ms
            </Badge>
          ) : null}
          <Badge variant={badge.variant}>{badge.label}</Badge>
        </div>
      </div>

      {loc.detailText ? (
        <p className="break-words pl-5 font-mono text-[10px] leading-snug text-[var(--text-secondary)]">
          {loc.detailText}
        </p>
      ) : null}

      {loc.hint ? (
        <p className="pl-5 text-[11px] leading-snug text-[var(--warning)]">{loc.hint}</p>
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
      <ul className="flex flex-col gap-1.5" aria-label="连通性诊断结果列表">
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
            className="flex w-full cursor-pointer items-center justify-between gap-2 px-2.5 py-1.5 text-left text-[11px] font-medium text-[var(--text-primary)]"
          >
            <span className="inline-flex items-center gap-1.5">
              <Terminal className="size-3.5 text-[var(--accent)]" aria-hidden="true" />
              <span>Mihomo 内核日志摘要（最近 {logs.length} 条）</span>
            </span>
            {logsOpen ? (
              <ChevronUp className="size-3.5 text-[var(--text-secondary)]" />
            ) : (
              <ChevronDown className="size-3.5 text-[var(--text-secondary)]" />
            )}
          </button>
          {logsOpen ? (
            <pre className="max-h-36 overflow-x-auto overflow-y-auto border-t border-[var(--border-hairline)] px-2.5 py-2 font-mono text-[10px] leading-relaxed whitespace-pre-wrap break-words text-[var(--text-secondary)]">
              {logs.map((line) => redactDiagnosticText(line)).join('\n')}
            </pre>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
