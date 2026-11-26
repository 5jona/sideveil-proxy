/**
 * Lifecycle status mutation handlers (`setEnabled`, `setMode`, `setAutoUpdate`, `rollbackNetwork`)
 * with ref-counted busy tracking and node-live sync.
 */

import { type RefObject, useCallback, useRef, useState } from 'react';
import { formatProxyError } from './errors.ts';
import type {
  ProxyMode,
  ProxyStatusResponse,
  SetAutoUpdateParams,
  SetEnabledParams,
  SetModeParams,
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
  setAutoUpdate: (params: SetAutoUpdateParams) => Promise<ProxyStatusResponse>;
  rollbackNetwork: () => Promise<ProxyStatusResponse>;
}

/**
 * Coordinates lifecycle status RPCs, user toasts, and post-mutation node sync.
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
        pushToast('请先在管理页导入并启用订阅后再开启代理', 'warning');
        return;
      }
      runStatusMutation(
        'click',
        true,
        () => setEnabled({ enabled }),
        enabled ? '代理已开启' : '代理已关闭',
        true,
      );
    },
    [pushToast, runStatusMutation, setEnabled, statusRef],
  );

  const handleChangeProxyMode = useCallback(
    (mode: ProxyMode) => {
      const toastFn = (res: ProxyStatusResponse) =>
        res.proxyMode === 'direct'
          ? { message: '已切换为直连模式（全部流量将直接联网）', tone: 'warning' as const }
          : res.proxyMode === 'global'
            ? { message: '已切换为全局代理模式', tone: 'info' as const }
            : { message: '已切换为规则分流模式', tone: 'info' as const };
      runStatusMutation('tick', false, () => setMode({ mode }), toastFn, true);
    },
    [runStatusMutation, setMode],
  );

  const handleChangeAutoUpdate = useCallback(
    (hours: number) =>
      runStatusMutation('tick', false, () => setAutoUpdate({ hours }), undefined, false),
    [runStatusMutation, setAutoUpdate],
  );

  const handleRollbackNetwork = useCallback(() => {
    runStatusMutation('heavy', true, () => rollbackNetwork(), '已停止代理并恢复手机默认网络', true);
  }, [rollbackNetwork, runStatusMutation]);

  const handleStartProxy = useCallback(() => handleToggleEnabled(true), [handleToggleEnabled]);

  return {
    busy,
    handleToggleEnabled,
    handleChangeProxyMode,
    handleChangeAutoUpdate,
    handleRollbackNetwork,
    handleStartProxy,
  };
}
