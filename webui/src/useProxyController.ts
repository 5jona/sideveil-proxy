import { type PluginBackendState, useHaptics, usePluginEvent } from '@pochita/sideveil-sdk';
import { useToast } from '@pochita/ui';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { formatProxyError } from './nodeState.ts';
import {
  type NodesListResponse,
  PROXY_EVENTS,
  type ProxyMode,
  type ProxyStatusResponse,
  type RoutingMode,
  type SubscriptionImportParams,
  type SubscriptionListResponse,
  type SubscriptionSummary,
} from './types.ts';
import { useProxyNodeActions } from './useProxyNodeActions.ts';
import { useProxyRpc } from './useProxyRpc.ts';

const INITIAL_STATUS: ProxyStatusResponse = {
  running: false,
  coreAvailable: false,
  coreVersion: null,
  proxyMode: 'rule',
  routingMode: 'tun',
  activeSubscriptionId: null,
  lastError: null,
  fallbackActive: false,
  mixedPort: 7890,
  autoUpdateHours: 24,
};

interface StatusMutationOptions {
  successToast?:
    | string
    | ((status: ProxyStatusResponse) => { message: string; tone: 'success' | 'warning' });
  syncNodes?: boolean;
}

export function useProxyController(isNativeHost: boolean, backendState: PluginBackendState) {
  const { trigger: triggerHaptic } = useHaptics();
  const { pushToast } = useToast();
  const rpc = useProxyRpc();

  const [status, setStatus] = useState<ProxyStatusResponse>(INITIAL_STATUS);
  const [subscriptions, setSubscriptions] = useState<SubscriptionSummary[]>([]);
  const [activeTab, setActiveTab] = useState<'nodes' | 'subscriptions' | 'settings'>('nodes');
  const [openImportSignal, setOpenImportSignal] = useState(0);
  const [refreshingSubId, setRefreshingSubId] = useState<string | null>(null);
  const [importingSub, setImportingSub] = useState(false);
  const [busy, setBusy] = useState(false);

  const statusRef = useRef(status);
  statusRef.current = status;

  const nodes = useProxyNodeActions({
    statusRef,
    triggerHaptic,
    pushToast,
    selectNode: rpc.selectNode,
    testDelay: rpc.testDelay,
    testGroupDelay: rpc.testGroupDelay,
  });

  const applySubscriptionList = useCallback((res: SubscriptionListResponse | null | undefined) => {
    if (!res || !Array.isArray(res.subscriptions)) return;
    setSubscriptions(res.subscriptions);
    setStatus((prev) => ({ ...prev, activeSubscriptionId: res.activeId }));
  }, []);

  const refreshAll = useCallback(
    async (silent = false) => {
      try {
        const [statusRes, subRes, nodesRes] = await Promise.all([
          rpc.getStatus(),
          rpc.listSubscriptions(),
          rpc.listNodes(),
        ]);
        if (statusRes) {
          statusRef.current = statusRes;
          setStatus(statusRes);
        }
        applySubscriptionList(subRes);
        nodes.applyNodesList(nodesRes);
      } catch (err) {
        if (!silent) throw err;
      }
    },
    [applySubscriptionList, nodes.applyNodesList, rpc],
  );

  useEffect(() => {
    if (isNativeHost && backendState === 'offline') return;
    void refreshAll(true);
  }, [backendState, isNativeHost, refreshAll]);

  usePluginEvent<ProxyStatusResponse>(PROXY_EVENTS.STATUS_CHANGED, (payload) => {
    if (payload && typeof payload === 'object') {
      statusRef.current = payload;
      setStatus(payload);
      if (!payload.running) nodes.setNodesLive(false);
    }
  });

  usePluginEvent<NodesListResponse>(PROXY_EVENTS.GROUPS_UPDATED, (payload) => {
    nodes.applyNodesList(payload);
  });

  const activeSubscriptionName = useMemo(
    () => subscriptions.find((item) => item.id === status.activeSubscriptionId)?.name ?? null,
    [status.activeSubscriptionId, subscriptions],
  );

  const runStatusMutation = useCallback(
    (
      haptic: 'click' | 'tick' | 'heavy',
      trackBusy: boolean,
      task: () => Promise<ProxyStatusResponse>,
      options?: StatusMutationOptions,
    ) => {
      void triggerHaptic(haptic);
      if (trackBusy) setBusy(true);
      void task()
        .then(async (res) => {
          if (res) {
            statusRef.current = res;
            setStatus(res);
          }
          if (options?.successToast && res) {
            if (typeof options.successToast === 'function') {
              const toast = options.successToast(res);
              pushToast(toast.message, toast.tone);
            } else {
              pushToast(options.successToast, 'success');
            }
          }
          if (options?.syncNodes) {
            nodes.applyNodesList(await rpc.listNodes());
          }
        })
        .catch((err) => pushToast(formatProxyError(err), 'danger'))
        .finally(() => {
          if (trackBusy) setBusy(false);
        });
    },
    [nodes.applyNodesList, pushToast, rpc, triggerHaptic],
  );

  const handleToggleEnabled = useCallback(
    (enabled: boolean) => {
      if (enabled && statusRef.current.activeSubscriptionId === null) {
        pushToast('请先导入并启用订阅后再启动代理', 'warning');
        return;
      }
      runStatusMutation('click', true, () => rpc.setEnabled({ enabled }), {
        syncNodes: true,
        successToast: (res) =>
          enabled && res.fallbackActive
            ? { message: '代理已启动，TUN 异常已自动降级为本地端口', tone: 'warning' }
            : { message: enabled ? '代理已启动' : '代理已停止', tone: 'success' },
      });
    },
    [pushToast, rpc, runStatusMutation],
  );

  const handleChangeTab = useCallback(
    (val: string) => {
      void triggerHaptic('tick');
      setActiveTab(val as 'nodes' | 'subscriptions' | 'settings');
    },
    [triggerHaptic],
  );

  const handleChangeProxyMode = useCallback(
    (mode: ProxyMode) => runStatusMutation('tick', false, () => rpc.setMode({ mode })),
    [rpc, runStatusMutation],
  );

  const handleChangeRoutingMode = useCallback(
    (routingMode: RoutingMode) =>
      runStatusMutation('click', true, () => rpc.setRoutingMode({ routingMode }), {
        successToast: routingMode === 'tun' ? '已切换至 TUN 透明接管' : '已切换至本地代理端口',
      }),
    [rpc, runStatusMutation],
  );

  const handleChangeAutoUpdate = useCallback(
    (hours: number) => runStatusMutation('tick', false, () => rpc.setAutoUpdate({ hours })),
    [rpc, runStatusMutation],
  );

  const handleRollbackNetwork = useCallback(
    () =>
      runStatusMutation('heavy', true, () => rpc.rollbackNetwork(), {
        syncNodes: true,
        successToast: '已停止代理并恢复宿主机网络',
      }),
    [rpc, runStatusMutation],
  );

  const handleGoToImport = useCallback(() => {
    void triggerHaptic('tick');
    setActiveTab('subscriptions');
    setOpenImportSignal((prev) => prev + 1);
  }, [triggerHaptic]);

  const handleStartProxy = useCallback(() => handleToggleEnabled(true), [handleToggleEnabled]);

  const handleImportSubscription = useCallback(
    async (params: SubscriptionImportParams) => {
      void triggerHaptic('click');
      setImportingSub(true);
      try {
        const res = await rpc.importSubscription(params);
        await refreshAll();
        pushToast(`已导入订阅「${res.subscription.name}」`, 'success');
      } catch (err) {
        pushToast(formatProxyError(err), 'danger');
        throw err;
      } finally {
        setImportingSub(false);
      }
    },
    [pushToast, refreshAll, rpc, triggerHaptic],
  );

  const handleSelectSubscription = useCallback(
    (id: string) => {
      void triggerHaptic('click');
      void rpc
        .selectSubscription({ id })
        .then((res) => {
          if (res) {
            statusRef.current = res;
            setStatus(res);
          }
          return refreshAll();
        })
        .then(() => pushToast('已切换当前订阅', 'success'))
        .catch((err) => pushToast(formatProxyError(err), 'danger'));
    },
    [pushToast, refreshAll, rpc, triggerHaptic],
  );

  const handleRefreshSubscription = useCallback(
    (id: string) => {
      void triggerHaptic('tick');
      setRefreshingSubId(id);
      void rpc
        .refreshSubscription({ id })
        .then((res) =>
          refreshAll().then(() => pushToast(`订阅「${res.subscription.name}」已更新`, 'success')),
        )
        .catch((err) => pushToast(formatProxyError(err), 'danger'))
        .finally(() => setRefreshingSubId((prev) => (prev === id ? null : prev)));
    },
    [pushToast, refreshAll, rpc, triggerHaptic],
  );

  const handleDeleteSubscription = useCallback(
    (id: string) => {
      void triggerHaptic('click');
      void rpc
        .deleteSubscription({ id })
        .then(() => refreshAll())
        .then(() => pushToast('已删除订阅', 'info'))
        .catch((err) => pushToast(formatProxyError(err), 'danger'));
    },
    [pushToast, refreshAll, rpc, triggerHaptic],
  );

  return {
    status,
    subscriptions,
    groups: nodes.groups,
    nodesLive: nodes.nodesLive,
    hasSubscription: status.activeSubscriptionId !== null,
    activeSubscriptionName,
    selectedGroupName: nodes.selectedGroupName,
    activeTab,
    openImportSignal,
    testingNode: nodes.testingNode,
    testingGroup: nodes.testingGroup,
    refreshingSubId,
    importingSub,
    busy,
    handleChangeTab,
    handleToggleEnabled,
    handleChangeProxyMode,
    handleChangeRoutingMode,
    handleChangeAutoUpdate,
    handleRollbackNetwork,
    handleSelectGroup: nodes.handleSelectGroup,
    handleSelectNode: nodes.handleSelectNode,
    handleTestNodeDelay: nodes.handleTestNodeDelay,
    handleTestGroupDelay: nodes.handleTestGroupDelay,
    handleGoToImport,
    handleStartProxy,
    handleImportSubscription,
    handleSelectSubscription,
    handleRefreshSubscription,
    handleDeleteSubscription,
  };
}
