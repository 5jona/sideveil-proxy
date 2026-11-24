/**
 * One-tap Android routing, DNS, GeoData, and Google/FCM connectivity diagnostics card.
 */

import { Badge, Button, Card, cn } from '@gojona/ui';
import { Activity, AlertTriangle, CheckCircle2, RefreshCw, XCircle } from 'lucide-react';
import type { DiagnosticCheckItem, DiagnosticStatus, DiagnosticsResponse } from '../types.ts';

interface DiagnosticMeta {
  title: string;
  warnHint: string;
}

const DIAGNOSTIC_META: Readonly<Record<string, DiagnosticMeta>> = {
  private_dns: {
    title: '私人 DNS 检查',
    warnHint:
      'Android 严格私人 DNS（指定主机名 DoT）可能拦截或绕过 Fake-IP，建议设为「自动」或「关闭」。',
  },
  routing_rule: {
    title: '内核策略路由与 TUN',
    warnHint:
      '检查 pref 9000 策略路由及 sideveil-tun0 IPv4/IPv6 网卡状态，异常时可重启代理或切换路由模式。',
  },
  geodata: {
    title: 'GeoIP / GeoSite 规则库',
    warnHint: '缺少或损坏的规则库会影响国内外分流，建议重新部署模块或刷新规则库。',
  },
  dns_hijack: {
    title: 'DNS 劫持与解析',
    warnHint: '确认 Fake-IP / Redir-Host 劫持与本地 DNS 解析链路工作正常。',
  },
  google_204: {
    title: 'Google 204 连通性',
    warnHint: '若超时或失败，请切换节点或在「节点」页执行分组测速。',
  },
  fcm_5228: {
    title: 'Google FCM 推送（5228）',
    warnHint: '确保所选节点支持 5228 端口出站，以免 Android 系统推送延迟或断连。',
  },
};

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

function DiagnosticRow({ item }: { item: DiagnosticCheckItem }) {
  const meta = DIAGNOSTIC_META[item.id];
  const badge = statusBadgeSpec(item.status);
  const title = meta?.title ?? item.id;
  const showHint = item.status !== 'ok' && Boolean(meta?.warnHint);

  return (
    <li className="flex flex-col gap-1 rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-2.5 py-2">
      <div className="flex items-start justify-between gap-2">
        <div className="flex min-w-0 flex-1 items-start gap-1.5">
          <StatusIcon status={item.status} />
          <div className="min-w-0 flex-1">
            <span className="block truncate text-xs font-medium text-[var(--text-primary)]">
              {title}
            </span>
            <p className="mt-0.5 break-words text-[11px] leading-snug text-[var(--text-secondary)]">
              {item.summary}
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

      {item.detail ? (
        <p className="break-all pl-5 font-mono text-[10px] leading-snug text-[var(--text-secondary)]">
          {item.detail}
        </p>
      ) : null}

      {showHint ? (
        <p className="pl-5 text-[11px] leading-snug text-[var(--warning)]">{meta?.warnHint}</p>
      ) : null}
    </li>
  );
}

/** Props for {@link DiagnosticsCard}. */
export interface DiagnosticsCardProps {
  diagnostics: DiagnosticsResponse | null;
  runningDiagnostics: boolean;
  onRunDiagnostics: () => Promise<void> | void;
}

/**
 * Renders the 6-item connectivity & Android routing diagnostics card.
 */
export function DiagnosticsCard({
  diagnostics,
  runningDiagnostics,
  onRunDiagnostics,
}: DiagnosticsCardProps) {
  const okCount = diagnostics?.items.filter((i) => i.status === 'ok').length ?? 0;
  const warnCount = diagnostics?.items.filter((i) => i.status === 'warn').length ?? 0;
  const failCount = diagnostics?.items.filter((i) => i.status === 'fail').length ?? 0;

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

      {diagnostics ? (
        <>
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge variant="success">{okCount} 正常</Badge>
            {warnCount > 0 ? <Badge variant="warning">{warnCount} 注意</Badge> : null}
            {failCount > 0 ? <Badge variant="danger">{failCount} 异常</Badge> : null}
          </div>
          <ul className="flex flex-col gap-1.5" aria-label="连通性诊断结果列表">
            {diagnostics.items.map((item) => (
              <DiagnosticRow key={item.id} item={item} />
            ))}
          </ul>
        </>
      ) : (
        <p className="rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-2.5 py-2 text-[11px] leading-relaxed text-[var(--text-secondary)]">
          点击「开始诊断」一次性检查 Android 私人 DNS、TUN 策略路由（pref 9000）、GeoData
          规则库、DNS 劫持、Google 204 及 FCM 5228 推送连通性。
        </p>
      )}
    </Card>
  );
}
