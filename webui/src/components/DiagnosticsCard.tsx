/**
 * System & network health checkup card (`proxy.runDiagnostics`) with causal Chinese root-cause
 * banner, quick repair actions, and collapsible checklist.
 */

import { Badge, Button, Card, cn, StatusBanner } from '@gojona/ui';
import { RefreshCw, ShieldCheck } from 'lucide-react';
import { useMemo } from 'react';
import {
  analyzeDiagnosticsRootCause,
  type DiagnosticQuickAction,
  type DiagnosticsContext,
} from '../diagnosticsHelpers.ts';
import type { DiagnosticsResponse } from '../types.ts';
import { DiagnosticsChecklist } from './DiagnosticsChecklist.tsx';

function formatCheckedTime(ms: number): string {
  try {
    return new Date(ms).toLocaleTimeString('zh-CN', {
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
      hour12: false,
    });
  } catch {
    return '';
  }
}

/** Props for {@link DiagnosticsCard}. */
export interface DiagnosticsCardProps {
  diagnostics: DiagnosticsResponse | null;
  runningDiagnostics: boolean;
  context: DiagnosticsContext;
  onRunDiagnostics: () => Promise<unknown>;
  onQuickAction?: (action: DiagnosticQuickAction) => void;
}

/**
 * Renders the system & network health checkup card with root-cause summary and quick fixes.
 */
export function DiagnosticsCard({
  diagnostics,
  runningDiagnostics,
  context,
  onRunDiagnostics,
  onQuickAction,
}: DiagnosticsCardProps) {
  const okCount = diagnostics?.items.filter((i) => i.status === 'ok').length ?? 0;
  const warnCount = diagnostics?.items.filter((i) => i.status === 'warn').length ?? 0;
  const failCount = diagnostics?.items.filter((i) => i.status === 'fail').length ?? 0;

  const conclusion = useMemo(
    () => (diagnostics ? analyzeDiagnosticsRootCause(diagnostics, context) : null),
    [context, diagnostics],
  );
  const quickAction = conclusion?.action;

  return (
    <Card className="flex flex-col gap-2.5 p-3.5">
      <div className="flex items-center justify-between gap-2">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <ShieldCheck className="size-4 shrink-0 text-[var(--accent)]" aria-hidden="true" />
          <div className="min-w-0">
            <span className="block truncate text-xs font-semibold text-[var(--text-primary)]">
              系统与网络健康体检
            </span>
            <p className="truncate text-[11px] text-[var(--text-secondary)]">
              {diagnostics
                ? `最近体检 ${formatCheckedTime(diagnostics.checkedAtMs)}`
                : '检查私人 DNS、透明通道、域名解析、规则库与推送'}
            </p>
          </div>
        </div>
        <Button
          size="sm"
          variant="secondary"
          disabled={runningDiagnostics}
          aria-label="运行系统与网络健康体检"
          onClick={() => void onRunDiagnostics()}
        >
          <RefreshCw className={cn('size-3', runningDiagnostics && 'animate-spin')} />
          <span>{runningDiagnostics ? '体检中...' : diagnostics ? '重检' : '体检'}</span>
        </Button>
      </div>

      {diagnostics && conclusion ? (
        <>
          <StatusBanner
            tone={conclusion.tone}
            title={conclusion.title}
            description={conclusion.description}
            action={
              quickAction && onQuickAction ? (
                <Button
                  size="sm"
                  variant="secondary"
                  aria-label={quickAction.label}
                  onClick={() => onQuickAction(quickAction.kind)}
                >
                  {quickAction.label}
                </Button>
              ) : undefined
            }
          />

          <div className="flex flex-wrap items-center gap-1.5">
            <Badge variant="success">{okCount} 正常</Badge>
            {warnCount > 0 ? <Badge variant="warning">{warnCount} 注意</Badge> : null}
            {failCount > 0 ? <Badge variant="danger">{failCount} 异常</Badge> : null}
          </div>

          <DiagnosticsChecklist
            key={diagnostics.checkedAtMs}
            items={diagnostics.items}
            coreLogTail={diagnostics.coreLogTail}
            defaultLogsOpen={failCount > 0}
          />
        </>
      ) : (
        <p className="rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-3 py-2 text-[11px] leading-relaxed text-[var(--text-secondary)]">
          自动排查私人 DNS 冲突、代理透明通道 (TUN)、域名防泄漏解析、分流规则库与 FCM
          推送状态；正常项默认折叠，异常项自动展开修复建议。
        </p>
      )}
    </Card>
  );
}
