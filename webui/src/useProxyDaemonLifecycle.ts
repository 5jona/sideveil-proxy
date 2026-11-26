/**
 * KernelSU Manager daemon reachability tracking and one-tap `service.sh --now` launcher.
 */

import { useBridge } from '@gojona/bridge';
import { type RefObject, useCallback, useState } from 'react';
import { formatProxyError } from './errors.ts';
import { isDaemonOfflineError, START_DAEMON_COMMAND } from './ksuBridge.ts';

export interface DaemonLifecycleDeps {
  mountedRef: RefObject<boolean>;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  refreshAll: (silent?: boolean) => Promise<void>;
}

/**
 * Tracks daemon online state in KernelSU Manager mode and provides a one-tap service starter.
 */
export function useProxyDaemonLifecycle({
  mountedRef,
  triggerHaptic,
  pushToast,
  refreshAll,
}: DaemonLifecycleDeps) {
  const bridge = useBridge();
  const [daemonOnline, setDaemonOnline] = useState(true);
  const [startingDaemon, setStartingDaemon] = useState(false);

  const markDaemonOnline = useCallback(() => setDaemonOnline(true), []);

  const observeDaemonError = useCallback(
    (err: unknown) => {
      if (mountedRef.current && isDaemonOfflineError(err)) {
        setDaemonOnline(false);
      }
    },
    [mountedRef],
  );

  const handleStartDaemon = useCallback(async () => {
    if (startingDaemon) return;
    void triggerHaptic('click');
    setStartingDaemon(true);
    try {
      const res = await bridge.exec(START_DAEMON_COMMAND, { timeoutMs: 15_000 });
      if (!mountedRef.current) return;
      if (res.errno !== 0) {
        pushToast(res.stderr.trim() || '启动代理服务失败，请检查模块权限', 'danger');
        return;
      }
      let online = false;
      for (let attempt = 0; attempt < 4; attempt += 1) {
        await new Promise((resolve) => window.setTimeout(resolve, 750));
        if (!mountedRef.current) return;
        try {
          await refreshAll(false);
          online = true;
          break;
        } catch {
          // Wait for service.sh --now and startup_restore to bind sideveil-proxy.sock.
        }
      }
      if (!mountedRef.current) return;
      pushToast(
        online ? '代理后台服务已启动' : '代理服务启动指令已执行，请稍候片刻再点击刷新',
        online ? 'success' : 'info',
      );
    } catch (err) {
      if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
    } finally {
      if (mountedRef.current) setStartingDaemon(false);
    }
  }, [bridge, mountedRef, pushToast, refreshAll, startingDaemon, triggerHaptic]);

  return {
    runtimeEnv: bridge.env,
    daemonOnline,
    startingDaemon,
    markDaemonOnline,
    observeDaemonError,
    handleStartDaemon,
  };
}
