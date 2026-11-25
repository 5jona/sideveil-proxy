/**
 * Activity & diagnostics tab combining 1-tap connectivity diagnostics and live active connections.
 */

import type { DiagnosticQuickAction, DiagnosticsContext } from '../diagnosticsHelpers.ts';
import type { DiagnosticsResponse, ListConnectionsResponse } from '../types.ts';
import { ConnectionsCard } from './ConnectionsCard.tsx';
import { DiagnosticsCard } from './DiagnosticsCard.tsx';

/** Props for {@link ActivityTab}. */
export interface ActivityTabProps {
  running: boolean;
  diagnostics: DiagnosticsResponse | null;
  runningDiagnostics: boolean;
  diagnosticsContext: DiagnosticsContext;
  connections: ListConnectionsResponse | null;
  connectionsLoading: boolean;
  connectionSearch: string;
  closingConnections: boolean;
  onRunDiagnostics: () => Promise<void> | void;
  onDiagnosticAction?: (action: DiagnosticQuickAction) => void;
  onChangeConnectionSearch: (value: string) => void;
  onRefreshConnections: () => void;
  onCloseConnections: () => Promise<void> | void;
}

/**
 * Renders the Activity tab (`连接`) with diagnostics checklist and real-time connection monitor.
 */
export function ActivityTab({
  running,
  diagnostics,
  runningDiagnostics,
  diagnosticsContext,
  connections,
  connectionsLoading,
  connectionSearch,
  closingConnections,
  onRunDiagnostics,
  onDiagnosticAction,
  onChangeConnectionSearch,
  onRefreshConnections,
  onCloseConnections,
}: ActivityTabProps) {
  return (
    <div className="flex flex-col gap-2.5">
      <DiagnosticsCard
        diagnostics={diagnostics}
        runningDiagnostics={runningDiagnostics}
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
