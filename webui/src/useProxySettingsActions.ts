/**
 * Advanced OpenClash-style proxy configuration and smart environment auto-toggle action hook.
 */

import { type RefObject, useCallback, useState } from 'react';
import { formatProxyError } from './errors.ts';
import {
  PROXY_DEFAULTS,
  type ProxySettingsResponse,
  type SmartNetworkEnv,
  type UpdateAdvancedConfigParams,
  type UpdateSmartToggleParams,
} from './types.ts';

/** Initial fallback settings snapshot used before the first `proxy.getSettings` response arrives. */
export const INITIAL_PROXY_SETTINGS: ProxySettingsResponse = {
  advanced: {
    ipv6: true,
    tunStack: 'gvisor',
    unifiedDelay: true,
    tcpConcurrent: true,
    dnsEnhancedMode: 'fake-ip',
    sniffEnabled: false,
    allowLan: false,
    logLevel: 'warning',
    mixedPort: PROXY_DEFAULTS.DEFAULT_MIXED_PORT,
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
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  refreshStatus: () => Promise<void>;
  updateAdvancedConfig: (params: UpdateAdvancedConfigParams) => Promise<ProxySettingsResponse>;
  updateSmartToggle: (params: UpdateSmartToggleParams) => Promise<ProxySettingsResponse>;
  evaluateSmartToggle: () => Promise<ProxySettingsResponse>;
}

/**
 * Manages persisted OpenClash-style advanced config, smart toggle rules, and on-demand detection.
 */
export function useProxySettingsActions({
  mountedRef,
  triggerHaptic,
  pushToast,
  refreshStatus,
  updateAdvancedConfig,
  updateSmartToggle,
  evaluateSmartToggle,
}: SettingsActionDeps) {
  const [settings, setSettings] = useState<ProxySettingsResponse>(INITIAL_PROXY_SETTINGS);
  const [savingAdvanced, setSavingAdvanced] = useState(false);
  const [savingSmartToggle, setSavingSmartToggle] = useState(false);
  const [evaluatingSmart, setEvaluatingSmart] = useState(false);

  const applySettings = useCallback((next: ProxySettingsResponse | null | undefined) => {
    if (!next?.advanced || !next?.smartToggle || !next?.smartState) return;
    setSettings(next);
  }, []);

  const handleUpdateAdvancedConfig = useCallback(
    async (patch: UpdateAdvancedConfigParams) => {
      void triggerHaptic('click');
      setSavingAdvanced(true);
      try {
        const res = await updateAdvancedConfig(patch);
        if (!mountedRef.current) return;
        applySettings(res);
        await refreshStatus();
        if (mountedRef.current) {
          pushToast('高级配置已保存并应用', 'success');
        }
      } catch (err) {
        if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
      } finally {
        if (mountedRef.current) setSavingAdvanced(false);
      }
    },
    [applySettings, mountedRef, pushToast, refreshStatus, triggerHaptic, updateAdvancedConfig],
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

  return {
    settings,
    savingAdvanced,
    savingSmartToggle,
    evaluatingSmart,
    applySettings,
    handleUpdateAdvancedConfig,
    handleUpdateSmartToggle,
    handleEvaluateSmartToggle,
  };
}
