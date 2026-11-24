/**
 * Root drawer state controller coordinating RPC invokers, push-event listeners,
 * visibility-gated telemetry, foreground app scope, and ref-counted busy tracking.
 */

import { type PluginBackendState, useHaptics, useScopeChanged } from '@gojona/sideveil-sdk';
import { useToast } from '@gojona/ui';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { formatProxyError } from './errors.ts';
import {
  isProxyTabId,
  PROXY_DEFAULTS,
  PROXY_EVENTS,
  type ProxyMode,
  type ProxyStatusResponse,
  type ProxyTabId,
  type RoutingMode,
  type SubscriptionListResponse,
} from './types.ts';
import { useProxyNodeActions } from './useProxyNodeActions.ts';
import { useProxyRpc, useTypedProxyEvent } from './useProxyRpc.ts';
import { useProxySettingsActions } from './useProxySettingsActions.ts';
import { useProxySubscriptionActions } from './useProxySubscriptionActions.ts';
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

type StatusToastSpec =
  | string
  | ((status: ProxyStatusResponse) => { message: string; tone: 'success' | 'warning' });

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
  const [busy, setBusy] = useState(false);

  const mountedRef = useRef(true);
  const busyCountRef = useRef(0);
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
    statusRef,
    triggerHaptic,
    pushToast,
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

  const refreshStatusOnly = useCallback(async () => {
    const statusRes = await rpc.getStatus();
    if (mountedRef.current && statusRes) {
      commitStatus(statusRes);
      if (!statusRes.running) nodes.setNodesLive(false);
    }
  }, [commitStatus, nodes, rpc]);

  const settingsActions = useProxySettingsActions({
    mountedRef,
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
        if (groupsEpochRef.current === groupsEpochAtStart) {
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
    [nodes.applyNodesList, nodes.selectGlobalGroupIfPresent, rpc, settingsActions.applySettings],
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

  useEffect(() => {
    if (isNativeHost && backendState === 'offline') return;
    void refreshAll(true);
  }, [backendState, isNativeHost, refreshAll]);

  useTypedProxyEvent(PROXY_EVENTS.STATUS_CHANGED, (payload) => {
    if (!mountedRef.current || !payload || typeof payload !== 'object') return;
    commitStatus(payload);
    if (!payload.running) nodes.setNodesLive(false);
    if (payload.proxyMode === 'global') {
      nodes.selectGlobalGroupIfPresent();
    }
  });

  useTypedProxyEvent(PROXY_EVENTS.GROUPS_UPDATED, (payload) => {
    if (!mountedRef.current) return;
    groupsEpochRef.current += 1;
    nodes.applyNodesList(payload);
    if (statusRef.current.proxyMode === 'global') {
      nodes.selectGlobalGroupIfPresent(payload?.groups);
    }
  });

  const activeSubscriptionName = useMemo(
    () => subs.subscriptions.find((item) => item.id === status.activeSubscriptionId)?.name ?? null,
    [status.activeSubscriptionId, subs.subscriptions],
  );

  const runStatusMutation = useCallback(
    (
      haptic: 'click' | 'tick' | 'heavy',
      trackBusy: boolean,
      task: () => Promise<ProxyStatusResponse>,
      successToast?: StatusToastSpec,
      onCommitted?: (res: ProxyStatusResponse) => void,
    ) => {
      void triggerHaptic(haptic);
      if (trackBusy) {
        busyCountRef.current += 1;
        setBusy(true);
      }
      void task()
        .then(async (res) => {
          if (!mountedRef.current) return;
          if (res) {
            commitStatus(res);
            if (!res.running) nodes.setNodesLive(false);
            onCommitted?.(res);
          }
          if (successToast && res) {
            const toast =
              typeof successToast === 'function'
                ? successToast(res)
                : { message: successToast, tone: 'success' as const };
            pushToast(toast.message, toast.tone);
          }
          if (!isNativeHost) {
            const mockNodes = await rpc.listNodes();
            if (mountedRef.current) {
              nodes.applyNodesList(mockNodes);
              if (res?.proxyMode === 'global') {
                nodes.selectGlobalGroupIfPresent(mockNodes?.groups);
              }
            }
          }
        })
        .catch((err) => {
          if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
        })
        .finally(() => {
          if (trackBusy) {
            busyCountRef.current = Math.max(0, busyCountRef.current - 1);
            if (mountedRef.current && busyCountRef.current === 0) setBusy(false);
          }
        });
    },
    [commitStatus, isNativeHost, nodes, pushToast, rpc, triggerHaptic],
  );

  const handleToggleEnabled = useCallback(
    (enabled: boolean) => {
      if (enabled && statusRef.current.activeSubscriptionId == null) {
        pushToast('请先导入并启用订阅后再启动代理', 'warning');
        return;
      }
      const toastFn = (res: ProxyStatusResponse) =>
        enabled && res.fallbackActive
          ? { message: '代理已启动，TUN 异常已自动降级为本地端口', tone: 'warning' as const }
          : { message: enabled ? '代理已启动' : '代理已停止', tone: 'success' as const };
      runStatusMutation('click', true, () => rpc.setEnabled({ enabled }), toastFn);
    },
    [pushToast, rpc, runStatusMutation],
  );

  const handleChangeTab = useCallback(
    (val: string) => {
      if (!isProxyTabId(val)) return;
      void triggerHaptic('tick');
      setActiveTab(val);
    },
    [triggerHaptic],
  );

  const handleChangeProxyMode = useCallback(
    (mode: ProxyMode) =>
      runStatusMutation(
        'tick',
        false,
        () => rpc.setMode({ mode }),
        undefined,
        (res) => {
          if (res.proxyMode === 'global') {
            nodes.selectGlobalGroupIfPresent();
          }
        },
      ),
    [nodes, rpc, runStatusMutation],
  );

  const handleChangeRoutingMode = useCallback(
    (routingMode: RoutingMode) => {
      const msg = routingMode === 'tun' ? '已切换至 TUN 透明接管' : '已切换至本地代理端口';
      runStatusMutation('click', true, () => rpc.setRoutingMode({ routingMode }), msg);
    },
    [rpc, runStatusMutation],
  );

  const handleChangeAutoUpdate = useCallback(
    (hours: number) => runStatusMutation('tick', false, () => rpc.setAutoUpdate({ hours })),
    [rpc, runStatusMutation],
  );

  const handleRollbackNetwork = useCallback(() => {
    runStatusMutation('heavy', true, () => rpc.rollbackNetwork(), '已停止代理并恢复宿主机网络');
  }, [rpc, runStatusMutation]);

  const handleGoToImport = useCallback(() => {
    void triggerHaptic('tick');
    setActiveTab('subscriptions');
    setOpenImportSignal((prev) => prev + 1);
  }, [triggerHaptic]);

  const handleStartProxy = useCallback(() => handleToggleEnabled(true), [handleToggleEnabled]);

  return {
    ...nodes,
    ...subs,
    ...settingsActions,
    ...telemetry,
    status,
    hasSubscription: status.activeSubscriptionId != null,
    activeSubscriptionName,
    foregroundPackage,
    activeTab,
    openImportSignal,
    busy,
    handleChangeTab,
    handleToggleEnabled,
    handleChangeProxyMode,
    handleChangeRoutingMode,
    handleChangeAutoUpdate,
    handleRollbackNetwork,
    handleGoToImport,
    handleStartProxy,
  };
}
