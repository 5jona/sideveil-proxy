/**
 * Subscription profile state and CRUD action handlers (`import`, `update`, `select`, `refresh`, `delete`).
 */

import { type RefObject, useCallback, useState } from 'react';
import { formatProxyError } from './errors.ts';
import type {
  ProxyStatusResponse,
  SubscriptionIdParams,
  SubscriptionImportParams,
  SubscriptionImportResponse,
  SubscriptionListResponse,
  SubscriptionRefreshResponse,
  SubscriptionSummary,
  UpdateSubscriptionParams,
} from './types.ts';

/** Dependencies injected into {@link useProxySubscriptionActions}. */
export interface SubscriptionActionDeps {
  mountedRef: RefObject<boolean>;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  commitStatus: (next: ProxyStatusResponse) => void;
  patchActiveSubscriptionId: (activeId: string | undefined) => void;
  refreshAll: (silent?: boolean) => Promise<void>;
  importSubscription: (params: SubscriptionImportParams) => Promise<SubscriptionImportResponse>;
  updateSubscription: (params: UpdateSubscriptionParams) => Promise<SubscriptionRefreshResponse>;
  selectSubscription: (params: SubscriptionIdParams) => Promise<ProxyStatusResponse>;
  refreshSubscription: (params: SubscriptionIdParams) => Promise<SubscriptionRefreshResponse>;
  deleteSubscription: (params: SubscriptionIdParams) => Promise<SubscriptionListResponse>;
}

/**
 * Manages stored subscription summaries, import/update/refresh loading flags, and CRUD RPCs.
 */
export function useProxySubscriptionActions({
  mountedRef,
  triggerHaptic,
  pushToast,
  commitStatus,
  patchActiveSubscriptionId,
  refreshAll,
  importSubscription,
  updateSubscription,
  selectSubscription,
  refreshSubscription,
  deleteSubscription,
}: SubscriptionActionDeps) {
  const [subscriptions, setSubscriptions] = useState<SubscriptionSummary[]>([]);
  const [refreshingSubId, setRefreshingSubId] = useState<string | null>(null);
  const [updatingSubId, setUpdatingSubId] = useState<string | null>(null);
  const [importingSub, setImportingSub] = useState(false);

  const applySubscriptionList = useCallback(
    (res: SubscriptionListResponse | null | undefined, allowStatusPatch: boolean) => {
      if (!res || !Array.isArray(res.subscriptions)) return;
      setSubscriptions(res.subscriptions);
      if (allowStatusPatch) {
        patchActiveSubscriptionId(res.activeId);
      }
    },
    [patchActiveSubscriptionId],
  );

  const handleImportSubscription = useCallback(
    async (params: SubscriptionImportParams) => {
      void triggerHaptic('click');
      setImportingSub(true);
      try {
        const res = await importSubscription(params);
        await refreshAll();
        if (mountedRef.current) pushToast(`已导入订阅「${res.subscription.name}」`, 'success');
      } catch (err) {
        if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
        throw err;
      } finally {
        if (mountedRef.current) setImportingSub(false);
      }
    },
    [importSubscription, mountedRef, pushToast, refreshAll, triggerHaptic],
  );

  const handleUpdateSubscription = useCallback(
    async (params: UpdateSubscriptionParams) => {
      void triggerHaptic('click');
      setUpdatingSubId(params.id);
      try {
        const res = await updateSubscription(params);
        await refreshAll();
        if (mountedRef.current) {
          pushToast(`已保存订阅「${res.subscription.name}」`, 'success');
        }
      } catch (err) {
        if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
        throw err;
      } finally {
        if (mountedRef.current) {
          setUpdatingSubId((prev) => (prev === params.id ? null : prev));
        }
      }
    },
    [mountedRef, pushToast, refreshAll, triggerHaptic, updateSubscription],
  );

  const handleSelectSubscription = useCallback(
    (id: string) => {
      void triggerHaptic('click');
      void selectSubscription({ id })
        .then((res) => {
          if (mountedRef.current && res) commitStatus(res);
          return refreshAll();
        })
        .then(() => {
          if (mountedRef.current) pushToast('已切换当前订阅', 'success');
        })
        .catch((err) => {
          if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
        });
    },
    [commitStatus, mountedRef, pushToast, refreshAll, selectSubscription, triggerHaptic],
  );

  const handleRefreshSubscription = useCallback(
    (id: string) => {
      void triggerHaptic('tick');
      setRefreshingSubId(id);
      void refreshSubscription({ id })
        .then((res) =>
          refreshAll().then(() => {
            if (mountedRef.current) pushToast(`订阅「${res.subscription.name}」已更新`, 'success');
          }),
        )
        .catch((err) => {
          if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
        })
        .finally(() => {
          if (mountedRef.current) setRefreshingSubId((prev) => (prev === id ? null : prev));
        });
    },
    [mountedRef, pushToast, refreshAll, refreshSubscription, triggerHaptic],
  );

  const handleDeleteSubscription = useCallback(
    (id: string) => {
      void triggerHaptic('click');
      void deleteSubscription({ id })
        .then(() => refreshAll())
        .then(() => {
          if (mountedRef.current) pushToast('已删除订阅', 'info');
        })
        .catch((err) => {
          if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
        });
    },
    [deleteSubscription, mountedRef, pushToast, refreshAll, triggerHaptic],
  );

  return {
    subscriptions,
    refreshingSubId,
    updatingSubId,
    importingSub,
    applySubscriptionList,
    handleImportSubscription,
    handleUpdateSubscription,
    handleSelectSubscription,
    handleRefreshSubscription,
    handleDeleteSubscription,
  };
}
