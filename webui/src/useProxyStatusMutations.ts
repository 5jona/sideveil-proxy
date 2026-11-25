/**
 * Lifecycle status mutation handlers (`setEnabled`, `setMode`, `setRoutingMode`,
 * `setAutoUpdate`, `rollbackNetwork`) with ref-counted busy tracking and node-live sync.
 */

import { type RefObject, useCallback, useRef, useState } from 'react';
import { formatProxyError } from './errors.ts';
import type {
  ProxyMode,
  ProxyStatusResponse,
  RoutingMode,
  SetAutoUpdateParams,
  SetEnabledParams,
  SetModeParams,
  SetRoutingModeParams,
} from './types.ts';

type StatusToastSpec =
  | string
  | ((status: ProxyStatusResponse) => { message: string; tone: 'success' | 'warning' | 'info' });

export interface StatusMutationDeps {
  mountedRef: RefObject<boolean>;
  statusRef: RefObject<ProxyStatusResponse>;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  commitStatus: (next: ProxyStatusResponse) => void;
  setNodesLive: (live: boolean) => void;
  syncNodesSnapshot: (targetStatus?: ProxyStatusResponse | null) => Promise<void>;
  refreshAll: (silent?: boolean) => Promise<void>;
  setEnabled: (params: SetEnabledParams) => Promise<ProxyStatusResponse>;
  setMode: (params: SetModeParams) => Promise<ProxyStatusResponse>;
  setRoutingMode: (params: SetRoutingModeParams) => Promise<ProxyStatusResponse>;
  setAutoUpdate: (params: SetAutoUpdateParams) => Promise<ProxyStatusResponse>;
  rollbackNetwork: () => Promise<ProxyStatusResponse>;
}

/**
 * Coordinates lifecycle status RPCs, fallback-aware user toasts, and post-mutation node sync.
 */
export function useProxyStatusMutations({
  mountedRef,
  statusRef,
  triggerHaptic,
  pushToast,
  commitStatus,
  setNodesLive,
  syncNodesSnapshot,
  refreshAll,
  setEnabled,
  setMode,
  setRoutingMode,
  setAutoUpdate,
  rollbackNetwork,
}: StatusMutationDeps) {
  const [busy, setBusy] = useState(false);
  const busyCountRef = useRef(0);

  const runStatusMutation = useCallback(
    (
      haptic: 'click' | 'tick' | 'heavy',
      trackBusy: boolean,
      task: () => Promise<ProxyStatusResponse>,
      successToast?: StatusToastSpec,
      syncNodesAfter = true,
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
            if (!res.running) setNodesLive(false);
          }
          if (successToast && res) {
            const toast =
              typeof successToast === 'function'
                ? successToast(res)
                : { message: successToast, tone: 'success' as const };
            pushToast(toast.message, toast.tone);
          }
          if (syncNodesAfter && res) {
            await syncNodesSnapshot(res);
          }
        })
        .catch((err) => {
          void refreshAll(true);
          if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
        })
        .finally(() => {
          if (trackBusy) {
            busyCountRef.current = Math.max(0, busyCountRef.current - 1);
            if (mountedRef.current && busyCountRef.current === 0) setBusy(false);
          }
        });
    },
    [
      commitStatus,
      mountedRef,
      pushToast,
      refreshAll,
      setNodesLive,
      syncNodesSnapshot,
      triggerHaptic,
    ],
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
      runStatusMutation('click', true, () => setEnabled({ enabled }), toastFn, true);
    },
    [pushToast, runStatusMutation, setEnabled, statusRef],
  );

  const handleChangeProxyMode = useCallback(
    (mode: ProxyMode) => {
      const toastFn = (res: ProxyStatusResponse) =>
        res.proxyMode === 'direct'
          ? { message: '已切换为直连模式（全部流量将绕过代理节点）', tone: 'warning' as const }
          : res.proxyMode === 'global'
            ? { message: '已切换为全局代理模式', tone: 'info' as const }
            : { message: '已切换为规则分流模式', tone: 'info' as const };
      runStatusMutation('tick', false, () => setMode({ mode }), toastFn, true);
    },
    [runStatusMutation, setMode],
  );

  const handleChangeRoutingMode = useCallback(
    (routingMode: RoutingMode) => {
      const toastFn = (res: ProxyStatusResponse) =>
        routingMode === 'tun' && res.fallbackActive
          ? { message: 'TUN 透明接管异常，已自动回退至本地混合端口', tone: 'warning' as const }
          : {
              message: routingMode === 'tun' ? '已切换至 TUN 透明接管' : '已切换至纯本地代理端口',
              tone: 'success' as const,
            };
      runStatusMutation('click', true, () => setRoutingMode({ routingMode }), toastFn, true);
    },
    [runStatusMutation, setRoutingMode],
  );

  const handleRetryTun = useCallback(
    () => handleChangeRoutingMode('tun'),
    [handleChangeRoutingMode],
  );

  const handleChangeAutoUpdate = useCallback(
    (hours: number) =>
      runStatusMutation('tick', false, () => setAutoUpdate({ hours }), undefined, false),
    [runStatusMutation, setAutoUpdate],
  );

  const handleRollbackNetwork = useCallback(() => {
    runStatusMutation('heavy', true, () => rollbackNetwork(), '已停止代理并恢复宿主机网络', true);
  }, [rollbackNetwork, runStatusMutation]);

  const handleStartProxy = useCallback(() => handleToggleEnabled(true), [handleToggleEnabled]);

  return {
    busy,
    handleToggleEnabled,
    handleChangeProxyMode,
    handleChangeRoutingMode,
    handleRetryTun,
    handleChangeAutoUpdate,
    handleRollbackNetwork,
    handleStartProxy,
  };
}
