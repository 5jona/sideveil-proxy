/**
 * Visibility-gated live traffic polling, active connection inspection, and connectivity diagnostics.
 * Polling pauses automatically when the SideVeil drawer or WebView document is hidden, or when
 * the proxy core is stopped, ensuring zero background battery drain.
 */

import { usePanelVisibility } from '@gojona/sideveil-sdk';
import { type RefObject, useCallback, useEffect, useRef, useState } from 'react';
import { formatProxyError } from './errors.ts';
import type {
  CloseConnectionsResponse,
  DiagnosticsResponse,
  ListConnectionsParams,
  ListConnectionsResponse,
  ProxyTabId,
  ProxyTrafficResponse,
} from './types.ts';

const TRAFFIC_POLL_INTERVAL_MS = 1500;
const CONNECTIONS_POLL_INTERVAL_MS = 2500;
const DEFAULT_CONNECTIONS_LIMIT = 80;

/** Dependencies injected into {@link useProxyTelemetry}. */
export interface ProxyTelemetryDeps {
  mountedRef: RefObject<boolean>;
  running: boolean;
  backendOnline: boolean;
  activeTab: ProxyTabId;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  getTraffic: () => Promise<ProxyTrafficResponse>;
  listConnections: (params: ListConnectionsParams) => Promise<ListConnectionsResponse>;
  closeConnections: () => Promise<CloseConnectionsResponse>;
  runDiagnostics: () => Promise<DiagnosticsResponse>;
}

/**
 * Coordinates live throughput polling, active connection list refreshes, connection flushes,
 * and on-demand Android routing/DNS/Google/FCM diagnostics.
 */
export function useProxyTelemetry({
  mountedRef,
  running,
  backendOnline,
  activeTab,
  triggerHaptic,
  pushToast,
  getTraffic,
  listConnections,
  closeConnections,
  runDiagnostics,
}: ProxyTelemetryDeps) {
  const { visible } = usePanelVisibility();
  const [traffic, setTraffic] = useState<ProxyTrafficResponse | null>(null);
  const [connections, setConnections] = useState<ListConnectionsResponse | null>(null);
  const [connectionsLoading, setConnectionsLoading] = useState(false);
  const [connectionSearch, setConnectionSearch] = useState('');
  const [closingConnections, setClosingConnections] = useState(false);
  const [diagnostics, setDiagnostics] = useState<DiagnosticsResponse | null>(null);
  const [runningDiagnostics, setRunningDiagnostics] = useState(false);

  const searchRef = useRef(connectionSearch);
  searchRef.current = connectionSearch;

  const fetchTraffic = useCallback(async () => {
    try {
      const res = await getTraffic();
      if (mountedRef.current && res) {
        setTraffic(res);
      }
    } catch {
      // Ignore transient poll errors while the core transitions state.
    }
  }, [getTraffic, mountedRef]);

  const fetchConnections = useCallback(
    async (manual = false, searchOverride?: string) => {
      if (manual) setConnectionsLoading(true);
      try {
        const trimmed = (searchOverride ?? searchRef.current).trim();
        const params: ListConnectionsParams = {
          limit: DEFAULT_CONNECTIONS_LIMIT,
          ...(trimmed.length > 0 ? { search: trimmed } : {}),
        };
        const res = await listConnections(params);
        if (mountedRef.current && res) {
          setConnections(res);
        }
      } catch (err) {
        if (manual && mountedRef.current) {
          pushToast(formatProxyError(err), 'danger');
        }
      } finally {
        if (manual && mountedRef.current) setConnectionsLoading(false);
      }
    },
    [listConnections, mountedRef, pushToast],
  );

  // Poll live speed & active connection count ONLY while visible and proxy is running.
  useEffect(() => {
    if (!running || !backendOnline) {
      setTraffic(null);
      return;
    }
    if (!visible) return;

    void fetchTraffic();
    const timer = window.setInterval(() => {
      if (!document.hidden) {
        void fetchTraffic();
      }
    }, TRAFFIC_POLL_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [backendOnline, fetchTraffic, running, visible]);

  // Poll detailed active connections ONLY while on the Activity tab, visible, and running.
  useEffect(() => {
    if (!running || !backendOnline) {
      setConnections(null);
      return;
    }
    if (activeTab !== 'activity' || !visible) return;

    void fetchConnections(false);
    const timer = window.setInterval(() => {
      if (!document.hidden) {
        void fetchConnections(false);
      }
    }, CONNECTIONS_POLL_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [activeTab, backendOnline, fetchConnections, running, visible]);

  // Refresh connections immediately when the search filter changes on the Activity tab.
  useEffect(() => {
    if (activeTab !== 'activity' || !running || !backendOnline || !visible) return;
    const debounce = window.setTimeout(() => {
      void fetchConnections(false, connectionSearch);
    }, 180);
    return () => window.clearTimeout(debounce);
  }, [activeTab, backendOnline, connectionSearch, fetchConnections, running, visible]);

  const handleRefreshConnections = useCallback(() => {
    if (!running) return;
    void triggerHaptic('tick');
    void fetchConnections(true);
  }, [fetchConnections, running, triggerHaptic]);

  const handleCloseConnections = useCallback(async () => {
    if (!running || closingConnections) return;
    void triggerHaptic('click');
    setClosingConnections(true);
    try {
      await closeConnections();
      if (!mountedRef.current) return;
      pushToast('已清理全部活跃连接', 'success');
      void fetchTraffic();
      if (activeTab === 'activity') {
        void fetchConnections(false);
      }
    } catch (err) {
      if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
    } finally {
      if (mountedRef.current) setClosingConnections(false);
    }
  }, [
    activeTab,
    closeConnections,
    closingConnections,
    fetchConnections,
    fetchTraffic,
    mountedRef,
    pushToast,
    running,
    triggerHaptic,
  ]);

  const handleRunDiagnostics = useCallback(async () => {
    if (runningDiagnostics) return;
    void triggerHaptic('click');
    setRunningDiagnostics(true);
    try {
      const res = await runDiagnostics();
      if (!mountedRef.current) return;
      setDiagnostics(res);
      const failCount = res.items.filter((item) => item.status === 'fail').length;
      const warnCount = res.items.filter((item) => item.status === 'warn').length;
      if (failCount > 0) {
        pushToast(`诊断完成：发现 ${failCount} 项异常`, 'danger');
      } else if (warnCount > 0) {
        pushToast(`诊断完成：发现 ${warnCount} 项提醒`, 'warning');
      } else {
        pushToast('连通性诊断全部正常', 'success');
      }
    } catch (err) {
      if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
    } finally {
      if (mountedRef.current) setRunningDiagnostics(false);
    }
  }, [mountedRef, pushToast, runDiagnostics, runningDiagnostics, triggerHaptic]);

  return {
    traffic,
    connections,
    connectionsLoading,
    connectionSearch,
    setConnectionSearch,
    closingConnections,
    diagnostics,
    runningDiagnostics,
    handleRefreshConnections,
    handleCloseConnections,
    handleRunDiagnostics,
  };
}
