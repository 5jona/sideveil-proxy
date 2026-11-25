/**
 * Root drawer state controller coordinating RPC invokers, event/visibility synchronization,
 * telemetry, foreground app scope, and status/subscription/settings sub-controllers.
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
  routingMode: 'tun',
  fallbackActive: false,
  mixedPort: PROXY_DEFAULTS.DEFAULT_MIXED_PORT,
  autoUpdateHours: PROXY_DEFAULTS.DEFAULT_AUTO_UPDATE_HOURS,
};

/**
 * Primary controller hook for the SideVeil Proxy drawer workbench.
 */
export function useProxyController(isNativeHost: boolean, backendState: PluginBackendState) {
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

  const backendOnline = !isNativeHost || backendState === 'online';
  const foregroundPackage = scope.foregroundPackage.trim() || null;

  useEffect(
    () => () => {
      mountedRef.current = false;
    },
    [],
  );

  const nodes = useProxyNodeActions({
    mountedRef,
    statusRef,
    triggerHaptic,
    pushToast,
    listNodes: rpc.listNodes,
    selectNode: rpc.selectNode,
    testDelay: rpc.testDelay,
    testGroupDelay: rpc.testGroupDelay,
  });

  const commitStatus = useCallback((next: ProxyStatusResponse) => {
    statusEpochRef.current += 1;
    statusRef.current = next;
    setStatus(next);
  }, []);

  const patchActiveSubscriptionId = useCallback(
    (activeSubscriptionId: string | undefined) =>
      setStatus((prev) => ({ ...prev, activeSubscriptionId })),
    [],
  );

  const applySubListRef = useRef<
    (res: SubscriptionListResponse | null | undefined, allowStatusPatch: boolean) => void
  >(() => {});

  const syncNodesSnapshot = useCallback(
    async (targetStatus?: ProxyStatusResponse | null) => {
      const nodesRes = await rpc.listNodes().catch(() => null);
      if (!mountedRef.current || !nodesRes) return;
      const effStatus = targetStatus ?? statusRef.current;
      nodes.applyNodesList(nodesRes, effStatus.activeSubscriptionId);
      if (effStatus.proxyMode === 'global') {
        nodes.selectGlobalGroupIfPresent(nodesRes.groups);
      }
    },
    [nodes.applyNodesList, nodes.selectGlobalGroupIfPresent, rpc],
  );

  const refreshStatusOnly = useCallback(async (): Promise<ProxyStatusResponse | null> => {
    const statusRes = await rpc.getStatus();
    if (!mountedRef.current || !statusRes) return null;
    commitStatus(statusRes);
    if (!statusRes.running) {
      nodes.setNodesLive(false);
    } else if (!nodes.nodesLiveRef.current) {
      await syncNodesSnapshot(statusRes);
    }
    return statusRes;
  }, [commitStatus, nodes.nodesLiveRef, nodes.setNodesLive, rpc, syncNodesSnapshot]);

  const settingsActions = useProxySettingsActions({
    mountedRef,
    statusRef,
    triggerHaptic,
    pushToast,
    refreshStatus: refreshStatusOnly,
    updateAdvancedConfig: rpc.updateAdvancedConfig,
    updateSmartToggle: rpc.updateSmartToggle,
    evaluateSmartToggle: rpc.evaluateSmartToggle,
    setAppRouting: rpc.setAppRouting,
    toggleAppPackage: rpc.toggleAppPackage,
  });

  const telemetry = useProxyTelemetry({
    mountedRef,
    running: status.running,
    backendOnline,
    activeTab,
    triggerHaptic,
    pushToast,
    getTraffic: rpc.getTraffic,
    listConnections: rpc.listConnections,
    closeConnections: rpc.closeConnections,
    runDiagnostics: rpc.runDiagnostics,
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
        if (!silent) throw err;
      }
    },
    [
      nodes.applyNodesList,
      nodes.nodesLiveRef,
      nodes.selectGlobalGroupIfPresent,
      rpc,
      settingsActions.applySettings,
    ],
  );

  const subs = useProxySubscriptionActions({
    mountedRef,
    triggerHaptic,
    pushToast,
    commitStatus,
    patchActiveSubscriptionId,
    refreshAll,
    importSubscription: rpc.importSubscription,
    updateSubscription: rpc.updateSubscription,
    selectSubscription: rpc.selectSubscription,
    refreshSubscription: rpc.refreshSubscription,
    deleteSubscription: rpc.deleteSubscription,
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
    mountedRef,
    statusRef,
    triggerHaptic,
    pushToast,
    commitStatus,
    setNodesLive: nodes.setNodesLive,
    syncNodesSnapshot,
    refreshAll,
    setEnabled: rpc.setEnabled,
    setMode: rpc.setMode,
    setRoutingMode: rpc.setRoutingMode,
    setAutoUpdate: rpc.setAutoUpdate,
    rollbackNetwork: rpc.rollbackNetwork,
  });

  const activeSubscription = useMemo(
    () => subs.subscriptions.find((item) => item.id === status.activeSubscriptionId) ?? null,
    [status.activeSubscriptionId, subs.subscriptions],
  );
  const activeSubscriptionName = activeSubscription?.name ?? null;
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
    void telemetry.handleRunDiagnostics();
  }, [telemetry.handleRunDiagnostics, triggerHaptic]);

  return {
    ...nodes,
    ...subs,
    ...settingsActions,
    ...telemetry,
    ...statusMutations,
    status,
    hasSubscription: status.activeSubscriptionId != null,
    activeSubscription,
    activeSubscriptionName,
    subscriptionAlert,
    foregroundPackage,
    activeTab,
    openImportSignal,
    handleChangeTab,
    handleGoToImport,
    handleOpenDiagnostics,
  };
}
