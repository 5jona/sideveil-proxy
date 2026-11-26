/**
 * Root state controller shared across the SideVeil Drawer (`drawer`) and KernelSU Manager
 * (`manager`) surfaces, coordinating RPCs, visibility sync, telemetry, and core updates.
 */

import { type PluginBackendState, useHaptics, useScopeChanged } from '@gojona/sideveil-sdk';
import { useToast } from '@gojona/ui';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { evaluateSubscriptionHealth } from './statusHelpers.ts';
import {
  isProxyTabId,
  PROXY_DEFAULTS,
  type ProxyStatusResponse,
  type ProxyTabId,
  type SubscriptionListResponse,
} from './types.ts';
import { useCoreUpdater } from './useCoreUpdater.ts';
import { useProxyDaemonLifecycle } from './useProxyDaemonLifecycle.ts';
import { useProxyNodeActions } from './useProxyNodeActions.ts';
import { useProxyRpc } from './useProxyRpc.ts';
import { useProxySettingsActions } from './useProxySettingsActions.ts';
import { useProxyStatusMutations } from './useProxyStatusMutations.ts';
import { useProxySubscriptionActions } from './useProxySubscriptionActions.ts';
import { useProxySyncEffects } from './useProxySyncEffects.ts';
import { useProxyTelemetry } from './useProxyTelemetry.ts';

const INITIAL_STATUS: ProxyStatusResponse = {
  running: false,
  coreAvailable: false,
  proxyMode: 'rule',
  mixedPort: PROXY_DEFAULTS.DEFAULT_MIXED_PORT,
  autoUpdateHours: PROXY_DEFAULTS.DEFAULT_AUTO_UPDATE_HOURS,
};

export interface ProxyControllerOptions {
  surface: 'drawer' | 'manager';
  isNativeHost: boolean;
  backendState: PluginBackendState;
}

/**
 * Primary controller hook shared by SideVeil Proxy drawer and KernelSU Manager webroot.
 */
export function useProxyController({
  surface,
  isNativeHost,
  backendState,
}: ProxyControllerOptions) {
  const { trigger: triggerHaptic } = useHaptics();
  const { pushToast } = useToast();
  const scope = useScopeChanged();
  const rpc = useProxyRpc();

  const [status, setStatus] = useState<ProxyStatusResponse>(INITIAL_STATUS);
  const [activeTab, setActiveTab] = useState<ProxyTabId>('nodes');
  const [openImportSignal, setOpenImportSignal] = useState(0);

  const mountedRef = useRef(true);
  const refreshGenRef = useRef(0);
  const statusEpochRef = useRef(0);
  const groupsEpochRef = useRef(0);
  const statusRef = useRef(status);
  statusRef.current = status;

  const refreshAllRef = useRef<(silent?: boolean) => Promise<void>>(async () => {});
  const applySubListRef = useRef<
    (res: SubscriptionListResponse | null | undefined, allowStatusPatch: boolean) => void
  >(() => {});

  const common = { mountedRef, triggerHaptic, pushToast };
  const daemon = useProxyDaemonLifecycle({
    ...common,
    refreshAll: useCallback((silent?: boolean) => refreshAllRef.current(silent), []),
  });

  const backendOnline =
    daemon.runtimeEnv === 'ksu' ? daemon.daemonOnline : !isNativeHost || backendState === 'online';
  const foregroundPackage = scope.foregroundPackage.trim() || null;

  useEffect(
    () => () => {
      mountedRef.current = false;
    },
    [],
  );

  const nodes = useProxyNodeActions({ ...common, statusRef, ...rpc });

  const commitStatus = useCallback(
    (next: ProxyStatusResponse) => {
      statusEpochRef.current += 1;
      statusRef.current = next;
      setStatus(next);
      daemon.markDaemonOnline();
    },
    [daemon.markDaemonOnline],
  );

  const patchActiveSubscriptionId = useCallback(
    (activeSubscriptionId: string | undefined) =>
      setStatus((prev) => ({ ...prev, activeSubscriptionId })),
    [],
  );

  const syncNodesSnapshot = useCallback(
    async (targetStatus?: ProxyStatusResponse | null) => {
      const nodesRes = await rpc.listNodes().catch(() => null);
      if (!mountedRef.current || !nodesRes) return;
      const eff = targetStatus ?? statusRef.current;
      nodes.applyNodesList(nodesRes, eff.activeSubscriptionId);
      if (eff.proxyMode === 'global') nodes.selectGlobalGroupIfPresent(nodesRes.groups);
    },
    [nodes.applyNodesList, nodes.selectGlobalGroupIfPresent, rpc],
  );

  const refreshStatusOnly = useCallback(async (): Promise<ProxyStatusResponse | null> => {
    try {
      const statusRes = await rpc.getStatus();
      if (!mountedRef.current || !statusRes) return null;
      commitStatus(statusRes);
      if (!statusRes.running) nodes.setNodesLive(false);
      else if (!nodes.nodesLiveRef.current) await syncNodesSnapshot(statusRes);
      return statusRes;
    } catch (err) {
      daemon.observeDaemonError(err);
      throw err;
    }
  }, [
    commitStatus,
    daemon.observeDaemonError,
    nodes.nodesLiveRef,
    nodes.setNodesLive,
    rpc,
    syncNodesSnapshot,
  ]);

  const settingsActions = useProxySettingsActions({
    ...common,
    refreshStatus: refreshStatusOnly,
    ...rpc,
  });

  const telemetry = useProxyTelemetry({
    ...common,
    runtimeEnv: daemon.runtimeEnv,
    running: status.running,
    backendOnline,
    activeTab,
    pollConnections: surface === 'manager',
    ...rpc,
  });

  const coreUpdater = useCoreUpdater({
    ...common,
    enabled: surface === 'manager' && activeTab === 'settings',
    backendOnline,
    refreshStatus: refreshStatusOnly,
    ...rpc,
  });

  const refreshAll = useCallback(
    async (silent = false) => {
      const gen = ++refreshGenRef.current;
      const statusEpochAtStart = statusEpochRef.current;
      const groupsEpochAtStart = groupsEpochRef.current;
      try {
        const [statusRes, subRes, nodesRes, settingsRes] = await Promise.all([
          rpc.getStatus(),
          rpc.listSubscriptions(),
          rpc.listNodes(),
          rpc.getSettings(),
        ]);
        if (!mountedRef.current || gen !== refreshGenRef.current) return;
        daemon.markDaemonOnline();
        const statusUnchanged = statusEpochRef.current === statusEpochAtStart;
        if (statusRes && statusUnchanged) {
          statusRef.current = statusRes;
          setStatus(statusRes);
        }
        applySubListRef.current(subRes, statusUnchanged);
        if (groupsEpochRef.current === groupsEpochAtStart || !nodes.nodesLiveRef.current) {
          nodes.applyNodesList(nodesRes, statusRes?.activeSubscriptionId ?? subRes?.activeId);
          if (statusRes?.proxyMode === 'global') {
            nodes.selectGlobalGroupIfPresent(nodesRes?.groups);
          }
        }
        settingsActions.applySettings(settingsRes);
      } catch (err) {
        daemon.observeDaemonError(err);
        if (!silent) throw err;
      }
    },
    [
      daemon.markDaemonOnline,
      daemon.observeDaemonError,
      nodes.applyNodesList,
      nodes.nodesLiveRef,
      nodes.selectGlobalGroupIfPresent,
      rpc,
      settingsActions.applySettings,
    ],
  );
  refreshAllRef.current = refreshAll;

  const subs = useProxySubscriptionActions({
    ...common,
    commitStatus,
    patchActiveSubscriptionId,
    refreshAll,
    ...rpc,
  });
  applySubListRef.current = subs.applySubscriptionList;

  useProxySyncEffects({
    mountedRef,
    isNativeHost,
    backendState,
    backendOnline,
    statusRef,
    nodesLiveRef: nodes.nodesLiveRef,
    groupsEpochRef,
    commitStatus,
    setNodesLive: nodes.setNodesLive,
    applyNodesList: nodes.applyNodesList,
    selectGlobalGroupIfPresent: nodes.selectGlobalGroupIfPresent,
    applySettings: settingsActions.applySettings,
    listNodes: rpc.listNodes,
    getSettings: rpc.getSettings,
    refreshAll,
  });

  const statusMutations = useProxyStatusMutations({
    ...common,
    statusRef,
    commitStatus,
    setNodesLive: nodes.setNodesLive,
    syncNodesSnapshot,
    refreshAll,
    ...rpc,
  });

  const activeSubscription = useMemo(
    () => subs.subscriptions.find((item) => item.id === status.activeSubscriptionId) ?? null,
    [status.activeSubscriptionId, subs.subscriptions],
  );
  const subscriptionAlert = useMemo(
    () => evaluateSubscriptionHealth(activeSubscription),
    [activeSubscription],
  );

  const handleChangeTab = useCallback(
    (val: string) => {
      if (!isProxyTabId(val)) return;
      void triggerHaptic('tick');
      setActiveTab(val);
    },
    [triggerHaptic],
  );

  const handleGoToImport = useCallback(() => {
    void triggerHaptic('tick');
    setActiveTab('subscriptions');
    setOpenImportSignal((prev) => prev + 1);
  }, [triggerHaptic]);

  const handleOpenDiagnostics = useCallback(() => {
    void triggerHaptic('tick');
    setActiveTab('activity');
    void telemetry.handleRunFullTest();
  }, [telemetry.handleRunFullTest, triggerHaptic]);

  return {
    ...nodes,
    ...subs,
    ...settingsActions,
    ...telemetry,
    ...coreUpdater,
    ...statusMutations,
    status,
    runtimeEnv: daemon.runtimeEnv,
    daemonOnline: daemon.daemonOnline,
    startingDaemon: daemon.startingDaemon,
    handleStartDaemon: daemon.handleStartDaemon,
    hasSubscription: status.activeSubscriptionId != null,
    activeSubscription,
    activeSubscriptionName: activeSubscription?.name ?? null,
    subscriptionAlert,
    foregroundPackage,
    activeTab,
    openImportSignal,
    handleChangeTab,
    handleGoToImport,
    handleOpenDiagnostics,
    refreshAll,
  };
}
