/**
 * On-demand connection testing hook coordinating multi-site connectivity probes,
 * proxy vs direct egress IP checks, Android health diagnostics, and one-tap full checks.
 */

import { type RefObject, useCallback, useState } from 'react';
import { formatProxyError } from './errors.ts';
import type { ConnectivityTestResponse, DiagnosticsResponse, EgressIpResponse } from './types.ts';

export interface ConnectivityTestsDeps {
  mountedRef: RefObject<boolean>;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  runDiagnostics: () => Promise<DiagnosticsResponse>;
  testConnectivity: () => Promise<ConnectivityTestResponse>;
  checkEgressIp: () => Promise<EgressIpResponse>;
}

/**
 * Manages Test Center probe state and concurrent one-tap full network checks.
 */
export function useProxyConnectivityTests({
  mountedRef,
  triggerHaptic,
  pushToast,
  runDiagnostics,
  testConnectivity,
  checkEgressIp,
}: ConnectivityTestsDeps) {
  const [diagnostics, setDiagnostics] = useState<DiagnosticsResponse | null>(null);
  const [runningDiagnostics, setRunningDiagnostics] = useState(false);
  const [connectivity, setConnectivity] = useState<ConnectivityTestResponse | null>(null);
  const [testingConnectivity, setTestingConnectivity] = useState(false);
  const [egressIp, setEgressIp] = useState<EgressIpResponse | null>(null);
  const [checkingEgressIp, setCheckingEgressIp] = useState(false);
  const [runningFullTest, setRunningFullTest] = useState(false);

  const handleRunDiagnostics = useCallback(
    async (silentToast = false): Promise<DiagnosticsResponse | null> => {
      if (runningDiagnostics) return null;
      if (!silentToast) void triggerHaptic('click');
      setRunningDiagnostics(true);
      try {
        const res = await runDiagnostics();
        if (!mountedRef.current) return null;
        setDiagnostics(res);
        if (!silentToast) {
          const failCount = res.items.filter((item) => item.status === 'fail').length;
          const warnCount = res.items.filter((item) => item.status === 'warn').length;
          if (failCount > 0) pushToast(`健康体检发现 ${failCount} 项异常`, 'danger');
          else if (warnCount > 0) pushToast(`健康体检发现 ${warnCount} 项提醒`, 'warning');
          else pushToast('系统健康体检全部正常', 'success');
        }
        return res;
      } catch (err) {
        if (!silentToast && mountedRef.current) pushToast(formatProxyError(err), 'danger');
        return null;
      } finally {
        if (mountedRef.current) setRunningDiagnostics(false);
      }
    },
    [mountedRef, pushToast, runDiagnostics, runningDiagnostics, triggerHaptic],
  );

  const handleTestConnectivity = useCallback(
    async (silentToast = false): Promise<ConnectivityTestResponse | null> => {
      if (testingConnectivity) return null;
      if (!silentToast) void triggerHaptic('click');
      setTestingConnectivity(true);
      try {
        const res = await testConnectivity();
        if (!mountedRef.current) return null;
        setConnectivity(res);
        if (!silentToast) {
          const okCount = res.sites.filter((s) => s.status === 'ok').length;
          pushToast(`常用网站测试完成：${okCount}/${res.sites.length} 项正常`, 'info');
        }
        return res;
      } catch (err) {
        if (!silentToast && mountedRef.current) pushToast(formatProxyError(err), 'danger');
        return null;
      } finally {
        if (mountedRef.current) setTestingConnectivity(false);
      }
    },
    [mountedRef, pushToast, testConnectivity, testingConnectivity, triggerHaptic],
  );

  const handleCheckEgressIp = useCallback(
    async (silentToast = false): Promise<EgressIpResponse | null> => {
      if (checkingEgressIp) return null;
      if (!silentToast) void triggerHaptic('click');
      setCheckingEgressIp(true);
      try {
        const res = await checkEgressIp();
        if (!mountedRef.current) return null;
        setEgressIp(res);
        if (!silentToast) {
          pushToast(
            res.proxy.ok ? '出口 IP 对比检测已完成' : '代理出口检测失败，已展示直连信息',
            res.proxy.ok ? 'success' : 'warning',
          );
        }
        return res;
      } catch (err) {
        if (!silentToast && mountedRef.current) pushToast(formatProxyError(err), 'danger');
        return null;
      } finally {
        if (mountedRef.current) setCheckingEgressIp(false);
      }
    },
    [checkEgressIp, checkingEgressIp, mountedRef, pushToast, triggerHaptic],
  );

  const handleRunFullTest = useCallback(async () => {
    if (runningFullTest) return;
    void triggerHaptic('click');
    setRunningFullTest(true);
    try {
      const [connRes, , diagRes] = await Promise.all([
        handleTestConnectivity(true),
        handleCheckEgressIp(true),
        handleRunDiagnostics(true),
      ]);
      if (!mountedRef.current) return;
      const diagFails = diagRes?.items.filter((item) => item.status === 'fail').length ?? 0;
      const siteOk = connRes?.sites.filter((item) => item.status === 'ok').length ?? 0;
      const siteTotal = connRes?.sites.length ?? 0;
      if (diagFails > 0) {
        pushToast(`全面测试完成：发现 ${diagFails} 项异常，请查看详情`, 'warning');
      } else if (siteTotal > 0) {
        pushToast(`全面测试完成：网站连通 ${siteOk}/${siteTotal} 项正常`, 'success');
      } else {
        pushToast('全面网络测试已完成', 'success');
      }
    } finally {
      if (mountedRef.current) setRunningFullTest(false);
    }
  }, [
    handleCheckEgressIp,
    handleRunDiagnostics,
    handleTestConnectivity,
    mountedRef,
    pushToast,
    runningFullTest,
    triggerHaptic,
  ]);

  return {
    diagnostics,
    runningDiagnostics,
    connectivity,
    testingConnectivity,
    egressIp,
    checkingEgressIp,
    runningFullTest,
    handleRunDiagnostics,
    handleTestConnectivity,
    handleCheckEgressIp,
    handleRunFullTest,
  };
}
