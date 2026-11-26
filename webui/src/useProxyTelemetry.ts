/**
 * Visibility-gated live traffic polling and active connection inspection hook.
 * On-demand connectivity/egress/diagnostics probes live in `useProxyConnectivityTests.ts`.
 */

import type { RuntimeEnv } from '@gojona/bridge';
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

const DEFAULT_TRAFFIC_POLL_INTERVAL_MS = 1800;
const KSU_TRAFFIC_POLL_INTERVAL_MS = 2200;
const CONNECTIONS_POLL_INTERVAL_MS = 2500;
const DEFAULT_CONNECTIONS_LIMIT = 80;

/** Dependencies injected into {@link useProxyTelemetry}. */
export interface ProxyTelemetryDeps {
  mountedRef: RefObject<boolean>;
  runtimeEnv?: RuntimeEnv;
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
  runtimeEnv,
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
  const [docVisible, setDocVisible] = useState(
    () => typeof document === 'undefined' || !document.hidden,
  );
  const [traffic, setTraffic] = useState<ProxyTrafficResponse | null>(null);
  const [connections, setConnections] = useState<ListConnectionsResponse | null>(null);
  const [connectionsLoading, setConnectionsLoading] = useState(false);
  const [connectionSearch, setConnectionSearch] = useState('');
  const [closingConnections, setClosingConnections] = useState(false);

  const searchRef = useRef(connectionSearch);
  searchRef.current = connectionSearch;
  const prevConnSampleRef = useRef<{
    uploadTotal: number;
    downloadTotal: number;
    atMs: number;
  } | null>(null);

  useEffect(() => {
    if (typeof document === 'undefined') return;
    const onVisibilityChange = () => setDocVisible(!document.hidden);
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => document.removeEventListener('visibilitychange', onVisibilityChange);
  }, []);

  const effectiveVisible = visible && docVisible;
  const useConnectionsForTraffic = pollConnections && activeTab === 'activity';
  const trafficPollIntervalMs =
    runtimeEnv === 'ksu' ? KSU_TRAFFIC_POLL_INTERVAL_MS : DEFAULT_TRAFFIC_POLL_INTERVAL_MS;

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
        if (!mountedRef.current || !res) return;
        setConnections(res);
        const nowMs = Date.now();
        const prev = prevConnSampleRef.current;
        if (prev && nowMs > prev.atMs) {
          const dtSec = (nowMs - prev.atMs) / 1000;
          const upBps =
            res.uploadTotal >= prev.uploadTotal
              ? Math.round((res.uploadTotal - prev.uploadTotal) / dtSec)
              : 0;
          const downBps =
            res.downloadTotal >= prev.downloadTotal
              ? Math.round((res.downloadTotal - prev.downloadTotal) / dtSec)
              : 0;
          setTraffic({
            upBps,
            downBps,
            upTotal: res.uploadTotal,
            downTotal: res.downloadTotal,
            activeConnections: res.totalCount,
          });
        } else {
          setTraffic((prevTraffic) => ({
            upBps: prevTraffic?.upBps ?? 0,
            downBps: prevTraffic?.downBps ?? 0,
            upTotal: res.uploadTotal,
            downTotal: res.downloadTotal,
            activeConnections: res.totalCount,
          }));
        }
        prevConnSampleRef.current = {
          uploadTotal: res.uploadTotal,
          downloadTotal: res.downloadTotal,
          atMs: nowMs,
        };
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
      prevConnSampleRef.current = null;
      setTraffic(null);
      return;
    }
    if (!effectiveVisible || useConnectionsForTraffic) return;
    void fetchTraffic();
    const timer = window.setInterval(() => {
      void fetchTraffic();
    }, trafficPollIntervalMs);
    return () => window.clearInterval(timer);
  }, [
    backendOnline,
    effectiveVisible,
    fetchTraffic,
    running,
    trafficPollIntervalMs,
    useConnectionsForTraffic,
  ]);

  useEffect(() => {
    if (!pollConnections || !running || !backendOnline) {
      prevConnSampleRef.current = null;
      if (!running || !backendOnline) setConnections(null);
      return;
    }
    if (activeTab !== 'activity' || !effectiveVisible) {
      prevConnSampleRef.current = null;
      return;
    }
    void fetchConnections(false);
    const timer = window.setInterval(() => {
      void fetchConnections(false);
    }, CONNECTIONS_POLL_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [activeTab, backendOnline, effectiveVisible, fetchConnections, pollConnections, running]);

  useEffect(() => {
    if (
      !pollConnections ||
      activeTab !== 'activity' ||
      !running ||
      !backendOnline ||
      !effectiveVisible
    ) {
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
    effectiveVisible,
    fetchConnections,
    pollConnections,
    running,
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
