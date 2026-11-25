/**
 * Subscription profile state and CRUD action handlers (`import`, `update`, `select`, `refresh`, `delete`).
 */

import { type RefObject, useCallback, useRef, useState } from 'react';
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
 * Manages stored subscription summaries, in-flight CRUD loading flags, and auto-refresh on URL edits.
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
  const [selectingSubId, setSelectingSubId] = useState<string | null>(null);
  const [deletingSubId, setDeletingSubId] = useState<string | null>(null);
  const [importingSub, setImportingSub] = useState(false);

  const selectingRef = useRef<string | null>(null);
  const deletingRef = useRef<string | null>(null);
  const refreshingRef = useRef<string | null>(null);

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
      const hasNewUrl = Boolean(params.url && params.url.trim().length > 0);
      try {
        const res = await updateSubscription(params);
        if (hasNewUrl) {
          try {
            const refreshed = await refreshSubscription({ id: params.id });
            await refreshAll();
            if (mountedRef.current) {
              pushToast(`已保存并拉取「${refreshed.subscription.name}」最新节点`, 'success');
            }
            return;
          } catch (refreshErr) {
            await refreshAll(true);
            if (mountedRef.current) {
              pushToast(
                `链接已保存，但拉取最新节点失败：${formatProxyError(refreshErr)}`,
                'warning',
              );
            }
            return;
          }
        }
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
    [mountedRef, pushToast, refreshAll, refreshSubscription, triggerHaptic, updateSubscription],
  );

  const handleSelectSubscription = useCallback(
    (id: string) => {
      if (selectingRef.current !== null || deletingRef.current === id) return;
      void triggerHaptic('click');
      selectingRef.current = id;
      setSelectingSubId(id);
      void selectSubscription({ id })
        .then((res) => {
          if (mountedRef.current && res) commitStatus(res);
          return refreshAll();
        })
        .then(() => {
          if (mountedRef.current) pushToast('已切换当前订阅并重载节点', 'success');
        })
        .catch((err) => {
          if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
        })
        .finally(() => {
          selectingRef.current = null;
          if (mountedRef.current) setSelectingSubId((prev) => (prev === id ? null : prev));
        });
    },
    [commitStatus, mountedRef, pushToast, refreshAll, selectSubscription, triggerHaptic],
  );

  const handleRefreshSubscription = useCallback(
    (id: string) => {
      if (refreshingRef.current !== null || deletingRef.current === id) return;
      void triggerHaptic('tick');
      refreshingRef.current = id;
      setRefreshingSubId(id);
      void refreshSubscription({ id })
        .then((res) =>
          refreshAll().then(() => {
            if (mountedRef.current) pushToast(`订阅「${res.subscription.name}」已更新`, 'success');
          }),
        )
        .catch((err) => {
          void refreshAll(true);
          if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
        })
        .finally(() => {
          refreshingRef.current = null;
          if (mountedRef.current) setRefreshingSubId((prev) => (prev === id ? null : prev));
        });
    },
    [mountedRef, pushToast, refreshAll, refreshSubscription, triggerHaptic],
  );

  const handleDeleteSubscription = useCallback(
    (id: string) => {
      if (deletingRef.current !== null) return;
      void triggerHaptic('heavy');
      deletingRef.current = id;
      setDeletingSubId(id);
      void deleteSubscription({ id })
        .then(() => refreshAll())
        .then(() => {
          if (mountedRef.current) pushToast('已删除订阅', 'info');
        })
        .catch((err) => {
          if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
        })
        .finally(() => {
          deletingRef.current = null;
          if (mountedRef.current) setDeletingSubId((prev) => (prev === id ? null : prev));
        });
    },
    [deleteSubscription, mountedRef, pushToast, refreshAll, triggerHaptic],
  );

  return {
    subscriptions,
    refreshingSubId,
    updatingSubId,
    selectingSubId,
    deletingSubId,
    importingSub,
    applySubscriptionList,
    handleImportSubscription,
    handleUpdateSubscription,
    handleSelectSubscription,
    handleRefreshSubscription,
    handleDeleteSubscription,
  };
}
