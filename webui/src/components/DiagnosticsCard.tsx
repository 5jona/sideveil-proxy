/**
 * One-tap Android routing, DNS, GeoData, and Google/FCM connectivity diagnostics card
 * with causal Chinese root-cause banner, quick repair actions, and redacted report copy.
 */

import { useClipboard } from '@gojona/sideveil-sdk';
import { Badge, Button, Card, cn, StatusBanner, useToast } from '@gojona/ui';
import { Activity, Copy, RefreshCw } from 'lucide-react';
import { useMemo, useState } from 'react';
import {
  analyzeDiagnosticsRootCause,
  buildDiagnosticReportText,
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
  onRunDiagnostics: () => Promise<void> | void;
  onQuickAction?: (action: DiagnosticQuickAction) => void;
}

/**
 * Renders the 6-item connectivity & Android routing diagnostics card.
 */
export function DiagnosticsCard({
  diagnostics,
  runningDiagnostics,
  context,
  onRunDiagnostics,
  onQuickAction,
}: DiagnosticsCardProps) {
  const clipboard = useClipboard();
  const { pushToast } = useToast();
  const [copying, setCopying] = useState(false);

  const okCount = diagnostics?.items.filter((i) => i.status === 'ok').length ?? 0;
  const warnCount = diagnostics?.items.filter((i) => i.status === 'warn').length ?? 0;
  const failCount = diagnostics?.items.filter((i) => i.status === 'fail').length ?? 0;

  const conclusion = useMemo(
    () => (diagnostics ? analyzeDiagnosticsRootCause(diagnostics, context) : null),
    [context, diagnostics],
  );

  const handleCopyReport = async () => {
    if (!diagnostics || copying) return;
    setCopying(true);
    try {
      const report = buildDiagnosticReportText(diagnostics, context);
      const ok = await clipboard.writeText(report);
      if (ok) {
        pushToast('已复制脱敏诊断报告至剪贴板', 'success');
      } else {
        pushToast('复制失败，当前环境不支持剪贴板写入', 'warning');
      }
    } catch {
      pushToast('复制诊断报告失败', 'warning');
    } finally {
      setCopying(false);
    }
  };

  const quickAction = conclusion?.action;

  return (
    <Card className="flex flex-col gap-2.5 p-3">
      <div className="flex items-center justify-between gap-2">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <Activity className="size-4 shrink-0 text-[var(--accent)]" aria-hidden="true" />
          <div className="min-w-0">
            <span className="block truncate text-xs font-semibold text-[var(--text-primary)]">
              一键连通性诊断
            </span>
            <p className="truncate text-[11px] text-[var(--text-secondary)]">
              {diagnostics
                ? `最近检测 ${formatCheckedTime(diagnostics.checkedAtMs)}`
                : '检测私人 DNS、路由、规则库与 Google/FCM'}
            </p>
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {diagnostics ? (
            <Button
              size="icon-sm"
              variant="secondary"
              disabled={copying}
              aria-label="复制脱敏连通性诊断报告"
              title="复制诊断报告"
              onClick={() => void handleCopyReport()}
            >
              <Copy className="size-3.5" />
            </Button>
          ) : null}
          <Button
            size="sm"
            variant="pill"
            disabled={runningDiagnostics}
            aria-label="运行一键连通性诊断"
            onClick={() => void onRunDiagnostics()}
          >
            <RefreshCw className={cn('size-3', runningDiagnostics && 'animate-spin')} />
            <span>{runningDiagnostics ? '诊断中...' : '开始诊断'}</span>
          </Button>
        </div>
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

          <div className="flex flex-wrap items-center justify-between gap-1.5">
            <div className="flex flex-wrap items-center gap-1.5">
              <Badge variant="success">{okCount} 正常</Badge>
              {warnCount > 0 ? <Badge variant="warning">{warnCount} 注意</Badge> : null}
              {failCount > 0 ? <Badge variant="danger">{failCount} 异常</Badge> : null}
            </div>
            <button
              type="button"
              disabled={copying}
              aria-label="复制诊断报告文本"
              onClick={() => void handleCopyReport()}
              className="cursor-pointer text-[11px] font-medium text-[var(--accent)] hover:underline disabled:opacity-50"
            >
              {copying ? '复制中...' : '复制报告'}
            </button>
          </div>

          <DiagnosticsChecklist
            key={diagnostics.checkedAtMs}
            items={diagnostics.items}
            coreLogTail={diagnostics.coreLogTail}
            defaultLogsOpen={failCount > 0}
          />
        </>
      ) : (
        <p className="rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-2.5 py-2 text-[11px] leading-relaxed text-[var(--text-secondary)]">
          点击「开始诊断」自动检查 Android 私人 DNS、TUN 策略路由（pref 9000）、Fake-IP DNS
          劫持、GeoData 规则库及 Google 204 / FCM 5228 出站链路，并定位异常根因。
        </p>
      )}
    </Card>
  );
}
