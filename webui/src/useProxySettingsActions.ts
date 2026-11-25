/**
 * Advanced OpenClash-style proxy configuration, per-app split-tunneling,
 * and smart environment auto-toggle action hook.
 */

import { type RefObject, useCallback, useState } from 'react';
import { isPackageRouted } from './appRoutingHelpers.ts';
import { formatProxyError } from './errors.ts';
import {
  PROXY_DEFAULTS,
  type ProxySettingsResponse,
  type ProxyStatusResponse,
  type SetAppRoutingParams,
  type SmartNetworkEnv,
  type ToggleAppPackageParams,
  type UpdateAdvancedConfigParams,
  type UpdateSmartToggleParams,
} from './types.ts';

/** Initial fallback settings snapshot used before the first `proxy.getSettings` response arrives. */
export const INITIAL_PROXY_SETTINGS: ProxySettingsResponse = {
  advanced: {
    ipv6: true,
    tunStack: 'mixed',
    unifiedDelay: true,
    tcpConcurrent: true,
    dnsEnhancedMode: 'fake-ip',
    sniffEnabled: true,
    allowLan: false,
    logLevel: 'warning',
    mixedPort: PROXY_DEFAULTS.DEFAULT_MIXED_PORT,
    quicMode: 'reject',
  },
  smartToggle: {
    enabled: false,
    trustedSsids: [],
    probeOpenclash: true,
    openclashPort: PROXY_DEFAULTS.DEFAULT_OPENCLASH_PORT,
    autoDisableOnLan: true,
    autoEnableOutsideLan: true,
  },
  smartState: {
    environment: 'unknown',
    autoPaused: false,
  },
  appRouting: {
    mode: 'off',
    packages: [],
  },
};

function formatEnvToast(env: SmartNetworkEnv, autoPaused: boolean): string {
  const envLabel =
    env === 'openclash'
      ? '已检测到 OpenClash'
      : env === 'trusted_wifi'
        ? '已匹配受信任 Wi-Fi'
        : env === 'external'
          ? '当前处于外部网络'
          : '暂未获取到网络环境';
  return autoPaused ? `${envLabel}，已自动暂停代理` : envLabel;
}

/** Dependencies injected into {@link useProxySettingsActions}. */
export interface SettingsActionDeps {
  mountedRef: RefObject<boolean>;
  statusRef: RefObject<ProxyStatusResponse>;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  refreshStatus: () => Promise<ProxyStatusResponse | null>;
  updateAdvancedConfig: (params: UpdateAdvancedConfigParams) => Promise<ProxySettingsResponse>;
  updateSmartToggle: (params: UpdateSmartToggleParams) => Promise<ProxySettingsResponse>;
  evaluateSmartToggle: () => Promise<ProxySettingsResponse>;
  setAppRouting: (params: SetAppRoutingParams) => Promise<ProxySettingsResponse>;
  toggleAppPackage: (params: ToggleAppPackageParams) => Promise<ProxySettingsResponse>;
}

/**
 * Manages persisted OpenClash-style advanced config, per-app split-tunneling,
 * smart toggle rules, and on-demand environment detection.
 */
export function useProxySettingsActions({
  mountedRef,
  statusRef,
  triggerHaptic,
  pushToast,
  refreshStatus,
  updateAdvancedConfig,
  updateSmartToggle,
  evaluateSmartToggle,
  setAppRouting,
  toggleAppPackage,
}: SettingsActionDeps) {
  const [settings, setSettings] = useState<ProxySettingsResponse>(INITIAL_PROXY_SETTINGS);
  const [savingAdvanced, setSavingAdvanced] = useState(false);
  const [savingSmartToggle, setSavingSmartToggle] = useState(false);
  const [savingAppRouting, setSavingAppRouting] = useState(false);
  const [evaluatingSmart, setEvaluatingSmart] = useState(false);

  const applySettings = useCallback((next: ProxySettingsResponse | null | undefined) => {
    if (!next?.advanced || !next?.smartToggle || !next?.smartState) return;
    setSettings({
      ...next,
      appRouting: next.appRouting ?? { mode: 'off', packages: [] },
    });
  }, []);

  const handleUpdateAdvancedConfig = useCallback(
    async (patch: UpdateAdvancedConfigParams) => {
      void triggerHaptic('click');
      setSavingAdvanced(true);
      try {
        const res = await updateAdvancedConfig(patch);
        if (!mountedRef.current) return;
        applySettings(res);
        const latest = (await refreshStatus()) ?? statusRef.current;
        if (!mountedRef.current) return;
        if (latest.running && latest.fallbackActive) {
          pushToast('高级配置已保存，但 TUN 接管异常已降级为本地端口', 'warning');
        } else {
          pushToast('高级配置已保存并应用', 'success');
        }
      } catch (err) {
        await refreshStatus().catch(() => null);
        if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
      } finally {
        if (mountedRef.current) setSavingAdvanced(false);
      }
    },
    [
      applySettings,
      mountedRef,
      pushToast,
      refreshStatus,
      statusRef,
      triggerHaptic,
      updateAdvancedConfig,
    ],
  );

  const handleUpdateSmartToggle = useCallback(
    async (patch: UpdateSmartToggleParams, toastMessage?: string) => {
      void triggerHaptic('tick');
      setSavingSmartToggle(true);
      try {
        const res = await updateSmartToggle(patch);
        if (!mountedRef.current) return;
        applySettings(res);
        await refreshStatus();
        if (mountedRef.current && toastMessage) {
          pushToast(toastMessage, 'success');
        }
      } catch (err) {
        if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
      } finally {
        if (mountedRef.current) setSavingSmartToggle(false);
      }
    },
    [applySettings, mountedRef, pushToast, refreshStatus, triggerHaptic, updateSmartToggle],
  );

  const handleEvaluateSmartToggle = useCallback(async () => {
    void triggerHaptic('click');
    setEvaluatingSmart(true);
    try {
      const res = await evaluateSmartToggle();
      if (!mountedRef.current) return;
      applySettings(res);
      await refreshStatus();
      if (mountedRef.current && res?.smartState) {
        pushToast(
          formatEnvToast(res.smartState.environment, res.smartState.autoPaused),
          res.smartState.environment === 'unknown' ? 'warning' : 'info',
        );
      }
    } catch (err) {
      if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
    } finally {
      if (mountedRef.current) setEvaluatingSmart(false);
    }
  }, [applySettings, evaluateSmartToggle, mountedRef, pushToast, refreshStatus, triggerHaptic]);

  const handleSetAppRouting = useCallback(
    async (params: SetAppRoutingParams, toastMessage?: string) => {
      void triggerHaptic('click');
      setSavingAppRouting(true);
      try {
        const res = await setAppRouting(params);
        if (!mountedRef.current) return;
        applySettings(res);
        const latest = (await refreshStatus()) ?? statusRef.current;
        if (!mountedRef.current) return;
        if (latest.running && latest.fallbackActive) {
          pushToast('分流列表已保存，但 TUN 接管异常已回退至本地端口', 'warning');
        } else if (toastMessage) {
          pushToast(toastMessage, 'success');
        }
      } catch (err) {
        if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
      } finally {
        if (mountedRef.current) setSavingAppRouting(false);
      }
    },
    [applySettings, mountedRef, pushToast, refreshStatus, setAppRouting, statusRef, triggerHaptic],
  );

  const handleToggleAppPackage = useCallback(
    async (packageName: string, routed?: boolean) => {
      const trimmed = packageName.trim();
      if (!trimmed) return;
      void triggerHaptic('tick');
      setSavingAppRouting(true);
      try {
        const res = await toggleAppPackage(
          routed !== undefined ? { packageName: trimmed, routed } : { packageName: trimmed },
        );
        if (!mountedRef.current) return;
        applySettings(res);
        await refreshStatus();
        if (!mountedRef.current) return;
        const nowRouted = isPackageRouted(res.appRouting, trimmed);
        pushToast(nowRouted ? `已将 ${trimmed} 切回代理` : `已将 ${trimmed} 设为直连`, 'success');
      } catch (err) {
        if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
      } finally {
        if (mountedRef.current) setSavingAppRouting(false);
      }
    },
    [applySettings, mountedRef, pushToast, refreshStatus, toggleAppPackage, triggerHaptic],
  );

  return {
    settings,
    savingAdvanced,
    savingSmartToggle,
    savingAppRouting,
    evaluatingSmart,
    applySettings,
    handleUpdateAdvancedConfig,
    handleUpdateSmartToggle,
    handleEvaluateSmartToggle,
    handleSetAppRouting,
    handleToggleAppPackage,
  };
}
