/**
 * Mihomo core update controller hook with visibility-gated 800ms progress polling,
 * channel/mirror/proxy options, rollback, and bundled binary restore.
 */

import { usePanelVisibility } from '@gojona/sideveil-sdk';
import { type RefObject, useCallback, useEffect, useRef, useState } from 'react';
import { isCoreUpdateActive } from './connectivityHelpers.ts';
import { formatProxyError } from './errors.ts';
import type {
  CheckCoreUpdateParams,
  CoreUpdateInfo,
  CoreUpdatePhase,
  CoreUpdateStatusResponse,
  ProxyStatusResponse,
  StartCoreUpdateParams,
} from './types.ts';

const CORE_UPDATE_POLL_INTERVAL_MS = 800;

export interface CoreUpdaterDeps {
  mountedRef: RefObject<boolean>;
  enabled: boolean;
  backendOnline: boolean;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  refreshStatus: () => Promise<ProxyStatusResponse | null>;
  checkCoreUpdate: (params: CheckCoreUpdateParams) => Promise<CoreUpdateInfo>;
  startCoreUpdate: (params: StartCoreUpdateParams) => Promise<CoreUpdateStatusResponse>;
  getCoreUpdateStatus: () => Promise<CoreUpdateStatusResponse>;
  rollbackCore: () => Promise<CoreUpdateStatusResponse>;
  restoreBundledCore: () => Promise<CoreUpdateStatusResponse>;
}

/**
 * Coordinates Mihomo core version checks, background update progress polling, and rollback actions.
 */
export function useCoreUpdater({
  mountedRef,
  enabled,
  backendOnline,
  triggerHaptic,
  pushToast,
  refreshStatus,
  checkCoreUpdate,
  startCoreUpdate,
  getCoreUpdateStatus,
  rollbackCore,
  restoreBundledCore,
}: CoreUpdaterDeps) {
  const { visible } = usePanelVisibility();
  const [coreUpdateStatus, setCoreUpdateStatus] = useState<CoreUpdateStatusResponse | null>(null);
  const [checkingCoreUpdate, setCheckingCoreUpdate] = useState(false);
  const [startingCoreUpdate, setStartingCoreUpdate] = useState(false);
  const [rollingBackCore, setRollingBackCore] = useState(false);
  const [restoringCore, setRestoringCore] = useState(false);

  const prevPhaseRef = useRef<CoreUpdatePhase | null>(null);
  const phase = coreUpdateStatus?.phase ?? null;
  const activeUpdate = isCoreUpdateActive(phase);

  const fetchCoreUpdateStatus = useCallback(async () => {
    try {
      const res = await getCoreUpdateStatus();
      if (!mountedRef.current || !res) return;
      const prevPhase = prevPhaseRef.current;
      prevPhaseRef.current = res.phase;
      setCoreUpdateStatus(res);

      if (isCoreUpdateActive(prevPhase) && !isCoreUpdateActive(res.phase)) {
        void refreshStatus().catch(() => null);
        if (res.phase === 'succeeded') {
          pushToast(
            `Mihomo 内核已更新至 ${res.info.currentVersion ?? res.targetVersion ?? '最新版'}`,
            'success',
          );
        } else if (res.phase === 'failed') {
          pushToast(
            res.rolledBack
              ? `内核更新失败，已自动回滚至原版本 ${res.info.currentVersion ?? ''}`.trim()
              : res.message || '内核更新失败，请检查网络后重试',
            'danger',
          );
        }
      }
    } catch {
      // Ignore transient poll errors while Mihomo restarts.
    }
  }, [getCoreUpdateStatus, mountedRef, pushToast, refreshStatus]);

  useEffect(() => {
    if (!enabled || !backendOnline || !visible) return;
    void fetchCoreUpdateStatus();
  }, [backendOnline, enabled, fetchCoreUpdateStatus, visible]);

  useEffect(() => {
    if (!enabled || !backendOnline || !visible || !activeUpdate) return;
    const timer = window.setInterval(() => {
      if (!document.hidden) void fetchCoreUpdateStatus();
    }, CORE_UPDATE_POLL_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [activeUpdate, backendOnline, enabled, fetchCoreUpdateStatus, visible]);

  const handleCheckCoreUpdate = useCallback(
    async (params: CheckCoreUpdateParams) => {
      if (checkingCoreUpdate) return;
      void triggerHaptic('click');
      setCheckingCoreUpdate(true);
      try {
        const info = await checkCoreUpdate(params);
        if (!mountedRef.current) return;
        setCoreUpdateStatus((prev) => ({
          phase:
            prev?.phase === 'succeeded' || prev?.phase === 'failed'
              ? 'idle'
              : (prev?.phase ?? 'idle'),
          channel: info.channel,
          downloadedBytes: 0,
          rolledBack: false,
          info,
        }));
        prevPhaseRef.current = 'idle';
        if (info.updateAvailable && info.latestVersion) {
          pushToast(`发现新版本 Mihomo ${info.latestVersion}`, 'info');
        } else {
          pushToast('当前 Mihomo 内核已是最新版本', 'success');
        }
      } catch (err) {
        if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
      } finally {
        if (mountedRef.current) setCheckingCoreUpdate(false);
      }
    },
    [checkCoreUpdate, checkingCoreUpdate, mountedRef, pushToast, triggerHaptic],
  );

  const handleStartCoreUpdate = useCallback(
    async (params: StartCoreUpdateParams) => {
      if (startingCoreUpdate || activeUpdate) return;
      void triggerHaptic('click');
      setStartingCoreUpdate(true);
      try {
        const res = await startCoreUpdate(params);
        if (!mountedRef.current) return;
        prevPhaseRef.current = res.phase;
        setCoreUpdateStatus(res);
        pushToast('已开始下载并更新 Mihomo 内核', 'info');
      } catch (err) {
        if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
      } finally {
        if (mountedRef.current) setStartingCoreUpdate(false);
      }
    },
    [activeUpdate, mountedRef, pushToast, startCoreUpdate, startingCoreUpdate, triggerHaptic],
  );

  const handleRollbackCore = useCallback(async () => {
    if (rollingBackCore || activeUpdate) return;
    void triggerHaptic('heavy');
    setRollingBackCore(true);
    try {
      const res = await rollbackCore();
      if (!mountedRef.current) return;
      prevPhaseRef.current = res.phase;
      setCoreUpdateStatus(res);
      await refreshStatus().catch(() => null);
      if (mountedRef.current) {
        pushToast(`已回退至内核 ${res.info.currentVersion ?? '上一版本'}`, 'success');
      }
    } catch (err) {
      if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
    } finally {
      if (mountedRef.current) setRollingBackCore(false);
    }
  }, [
    activeUpdate,
    mountedRef,
    pushToast,
    refreshStatus,
    rollbackCore,
    rollingBackCore,
    triggerHaptic,
  ]);

  const handleRestoreBundledCore = useCallback(async () => {
    if (restoringCore || activeUpdate) return;
    void triggerHaptic('heavy');
    setRestoringCore(true);
    try {
      const res = await restoreBundledCore();
      if (!mountedRef.current) return;
      prevPhaseRef.current = res.phase;
      setCoreUpdateStatus(res);
      await refreshStatus().catch(() => null);
      if (mountedRef.current) {
        pushToast(`已恢复模块内置内核 ${res.info.bundledVersion ?? ''}`.trim(), 'success');
      }
    } catch (err) {
      if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
    } finally {
      if (mountedRef.current) setRestoringCore(false);
    }
  }, [
    activeUpdate,
    mountedRef,
    pushToast,
    refreshStatus,
    restoreBundledCore,
    restoringCore,
    triggerHaptic,
  ]);

  return {
    coreUpdateStatus,
    checkingCoreUpdate,
    startingCoreUpdate,
    rollingBackCore,
    restoringCore,
    handleCheckCoreUpdate,
    handleStartCoreUpdate,
    handleRollbackCore,
    handleRestoreBundledCore,
  };
}
