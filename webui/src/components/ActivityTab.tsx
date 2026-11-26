/**
 * Connection Test Center tab (`测试`) combining a one-tap full-check hero card,
 * multi-site reachability matrix, proxy vs direct egress IP comparison, system health
 * checkup, and live active connections monitor.
 */

import { useClipboard } from '@gojona/sideveil-sdk';
import { Button, Card, cn, useToast } from '@gojona/ui';
import { Activity, Copy, Play } from 'lucide-react';
import { useState } from 'react';
import {
  buildDiagnosticReportText,
  type DiagnosticQuickAction,
  type DiagnosticsContext,
} from '../diagnosticsHelpers.ts';
import type {
  ConnectivityTestResponse,
  DiagnosticsResponse,
  EgressIpResponse,
  ListConnectionsResponse,
} from '../types.ts';
import { ConnectionsCard } from './ConnectionsCard.tsx';
import { ConnectivityMatrixCard } from './ConnectivityMatrixCard.tsx';
import { DiagnosticsCard } from './DiagnosticsCard.tsx';
import { EgressIpCard } from './EgressIpCard.tsx';

/** Props for {@link ActivityTab}. */
export interface ActivityTabProps {
  running: boolean;
  diagnostics: DiagnosticsResponse | null;
  runningDiagnostics: boolean;
  connectivity: ConnectivityTestResponse | null;
  testingConnectivity: boolean;
  egressIp: EgressIpResponse | null;
  checkingEgressIp: boolean;
  runningFullTest: boolean;
  diagnosticsContext: DiagnosticsContext;
  connections: ListConnectionsResponse | null;
  connectionsLoading: boolean;
  connectionSearch: string;
  closingConnections: boolean;
  onRunFullTest: () => Promise<void> | void;
  onTestConnectivity: () => Promise<unknown>;
  onCheckEgressIp: () => Promise<unknown>;
  onRunDiagnostics: () => Promise<unknown>;
  onDiagnosticAction?: (action: DiagnosticQuickAction) => void;
  onChangeConnectionSearch: (value: string) => void;
  onRefreshConnections: () => void;
  onCloseConnections: () => Promise<void> | void;
}

/**
 * Renders the Test Center tab (`测试`) inside KernelSU Manager WebUI.
 */
export function ActivityTab({
  running,
  diagnostics,
  runningDiagnostics,
  connectivity,
  testingConnectivity,
  egressIp,
  checkingEgressIp,
  runningFullTest,
  diagnosticsContext,
  connections,
  connectionsLoading,
  connectionSearch,
  closingConnections,
  onRunFullTest,
  onTestConnectivity,
  onCheckEgressIp,
  onRunDiagnostics,
  onDiagnosticAction,
  onChangeConnectionSearch,
  onRefreshConnections,
  onCloseConnections,
}: ActivityTabProps) {
  const clipboard = useClipboard();
  const { pushToast } = useToast();
  const [copying, setCopying] = useState(false);

  const anyTesting =
    runningFullTest || testingConnectivity || checkingEgressIp || runningDiagnostics;
  const hasAnyResult = Boolean(connectivity || egressIp || diagnostics);

  const handleCopyReport = async () => {
    if (!hasAnyResult || copying) return;
    setCopying(true);
    try {
      const text = buildDiagnosticReportText(diagnostics, {
        ...diagnosticsContext,
        connectivity,
        egressIp,
      });
      const ok = await clipboard.writeText(text);
      pushToast(
        ok ? '已复制脱敏网络测试报告' : '复制失败，当前环境不支持剪贴板写入',
        ok ? 'success' : 'warning',
      );
    } catch {
      pushToast('复制测试报告失败', 'warning');
    } finally {
      setCopying(false);
    }
  };

  return (
    <div className="flex flex-col gap-3">
      <Card className="flex flex-col gap-2.5 p-3.5">
        <div className="flex items-start justify-between gap-2.5">
          <div className="flex min-w-0 flex-1 items-center gap-2.5">
            <div
              className="flex size-9 shrink-0 items-center justify-center rounded-[var(--radius-control)] bg-[var(--accent-soft)] text-[var(--accent)]"
              aria-hidden="true"
            >
              <Activity className="size-4" />
            </div>
            <div className="min-w-0">
              <h2 className="truncate text-sm font-semibold text-[var(--text-primary)]">
                网络连接测试中心
              </h2>
              <p className="mt-0.5 text-[11px] text-[var(--text-secondary)]">
                一键检测常用网站连通性、代理/直连出口 IP 与系统健康状态
              </p>
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <Button
            size="md"
            variant="primary"
            className="min-w-[140px] flex-1"
            disabled={anyTesting}
            aria-label="开始全面网络连接测试"
            onClick={() => void onRunFullTest()}
          >
            <Play className={cn('size-3.5', anyTesting && 'animate-pulse')} />
            <span>{anyTesting ? '正在全面测试...' : '开始全面测试'}</span>
          </Button>
          {hasAnyResult ? (
            <Button
              size="md"
              variant="secondary"
              disabled={copying}
              aria-label="复制脱敏网络测试报告"
              onClick={() => void handleCopyReport()}
            >
              <Copy className="size-3.5" />
              <span>{copying ? '复制中...' : '复制报告'}</span>
            </Button>
          ) : null}
        </div>
      </Card>

      <div className="pochita-adaptive-grid">
        <ConnectivityMatrixCard
          connectivity={connectivity}
          testing={testingConnectivity || runningFullTest}
          onTest={onTestConnectivity}
        />

        <EgressIpCard
          egressIp={egressIp}
          checking={checkingEgressIp || runningFullTest}
          onCheck={onCheckEgressIp}
        />
      </div>

      <DiagnosticsCard
        diagnostics={diagnostics}
        runningDiagnostics={runningDiagnostics || runningFullTest}
        context={diagnosticsContext}
        onRunDiagnostics={onRunDiagnostics}
        onQuickAction={onDiagnosticAction}
      />

      <ConnectionsCard
        running={running}
        connections={connections}
        loading={connectionsLoading}
        search={connectionSearch}
        closing={closingConnections}
        onChangeSearch={onChangeConnectionSearch}
        onRefresh={onRefreshConnections}
        onCloseAll={onCloseConnections}
      />
    </div>
  );
}
