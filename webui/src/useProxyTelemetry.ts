/**
 * Visibility-gated live traffic polling and active connection inspection hook.
 * On-demand connectivity/egress/diagnostics probes live in `useProxyConnectivityTests.ts`.
 */

import { usePanelVisibility } from '@gojona/sideveil-sdk';
import { type RefObject, useCallback, useEffect, useRef, useState } from 'react';
import { formatProxyError } from './errors.ts';
import type {
  CloseConnectionsResponse,
  ConnectivityTestResponse,
  DiagnosticsResponse,
  EgressIpResponse,
  ListConnectionsParams,
  ListConnectionsResponse,
  ProxyTabId,
  ProxyTrafficResponse,
} from './types.ts';
import { useProxyConnectivityTests } from './useProxyConnectivityTests.ts';

const TRAFFIC_POLL_INTERVAL_MS = 1500;
const CONNECTIONS_POLL_INTERVAL_MS = 2500;
const DEFAULT_CONNECTIONS_LIMIT = 80;

/** Dependencies injected into {@link useProxyTelemetry}. */
export interface ProxyTelemetryDeps {
  mountedRef: RefObject<boolean>;
  running: boolean;
  backendOnline: boolean;
  activeTab: ProxyTabId;
  pollConnections: boolean;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  getTraffic: () => Promise<ProxyTrafficResponse>;
  listConnections: (params: ListConnectionsParams) => Promise<ListConnectionsResponse>;
  closeConnections: () => Promise<CloseConnectionsResponse>;
  runDiagnostics: () => Promise<DiagnosticsResponse>;
  testConnectivity: () => Promise<ConnectivityTestResponse>;
  checkEgressIp: () => Promise<EgressIpResponse>;
}

/**
 * Coordinates live throughput polling, active connection refreshes, and Test Center probes.
 */
export function useProxyTelemetry({
  mountedRef,
  running,
  backendOnline,
  activeTab,
  pollConnections,
  triggerHaptic,
  pushToast,
  getTraffic,
  listConnections,
  closeConnections,
  runDiagnostics,
  testConnectivity,
  checkEgressIp,
}: ProxyTelemetryDeps) {
  const { visible } = usePanelVisibility();
  const [traffic, setTraffic] = useState<ProxyTrafficResponse | null>(null);
  const [connections, setConnections] = useState<ListConnectionsResponse | null>(null);
  const [connectionsLoading, setConnectionsLoading] = useState(false);
  const [connectionSearch, setConnectionSearch] = useState('');
  const [closingConnections, setClosingConnections] = useState(false);

  const searchRef = useRef(connectionSearch);
  searchRef.current = connectionSearch;

  const tests = useProxyConnectivityTests({
    mountedRef,
    triggerHaptic,
    pushToast,
    runDiagnostics,
    testConnectivity,
    checkEgressIp,
  });

  const fetchTraffic = useCallback(async () => {
    try {
      const res = await getTraffic();
      if (mountedRef.current && res) setTraffic(res);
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
        if (mountedRef.current && res) setConnections(res);
      } catch (err) {
        if (manual && mountedRef.current) pushToast(formatProxyError(err), 'danger');
      } finally {
        if (manual && mountedRef.current) setConnectionsLoading(false);
      }
    },
    [listConnections, mountedRef, pushToast],
  );

  useEffect(() => {
    if (!running || !backendOnline) {
      setTraffic(null);
      return;
    }
    if (!visible) return;
    void fetchTraffic();
    const timer = window.setInterval(() => {
      if (!document.hidden) void fetchTraffic();
    }, TRAFFIC_POLL_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [backendOnline, fetchTraffic, running, visible]);

  useEffect(() => {
    if (!pollConnections || !running || !backendOnline) {
      if (!running || !backendOnline) setConnections(null);
      return;
    }
    if (activeTab !== 'activity' || !visible) return;
    void fetchConnections(false);
    const timer = window.setInterval(() => {
      if (!document.hidden) void fetchConnections(false);
    }, CONNECTIONS_POLL_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [activeTab, backendOnline, fetchConnections, pollConnections, running, visible]);

  useEffect(() => {
    if (!pollConnections || activeTab !== 'activity' || !running || !backendOnline || !visible) {
      return;
    }
    const debounce = window.setTimeout(() => {
      void fetchConnections(false, connectionSearch);
    }, 180);
    return () => window.clearTimeout(debounce);
  }, [
    activeTab,
    backendOnline,
    connectionSearch,
    fetchConnections,
    pollConnections,
    running,
    visible,
  ]);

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
      if (pollConnections && activeTab === 'activity') void fetchConnections(false);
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
    pollConnections,
    pushToast,
    running,
    triggerHaptic,
  ]);

  return {
    traffic,
    connections,
    connectionsLoading,
    connectionSearch,
    setConnectionSearch,
    closingConnections,
    handleRefreshConnections,
    handleCloseConnections,
    ...tests,
  };
}
