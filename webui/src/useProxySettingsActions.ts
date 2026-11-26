/**
 * Advanced Mihomo proxy configuration and per-app split-tunneling action hook.
 */

import { type RefObject, useCallback, useState } from 'react';
import { isPackageRouted } from './appRoutingHelpers.ts';
import { formatProxyError } from './errors.ts';
import {
  PROXY_DEFAULTS,
  type ProxySettingsResponse,
  type ProxyStatusResponse,
  type SetAppRoutingParams,
  type ToggleAppPackageParams,
  type UpdateAdvancedConfigParams,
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
  appRouting: {
    mode: 'off',
    packages: [],
  },
};

/** Dependencies injected into {@link useProxySettingsActions}. */
export interface SettingsActionDeps {
  mountedRef: RefObject<boolean>;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  refreshStatus: () => Promise<ProxyStatusResponse | null>;
  updateAdvancedConfig: (params: UpdateAdvancedConfigParams) => Promise<ProxySettingsResponse>;
  setAppRouting: (params: SetAppRoutingParams) => Promise<ProxySettingsResponse>;
  toggleAppPackage: (params: ToggleAppPackageParams) => Promise<ProxySettingsResponse>;
}

/**
 * Manages persisted Mihomo advanced configuration and per-app split-tunneling actions.
 */
export function useProxySettingsActions({
  mountedRef,
  triggerHaptic,
  pushToast,
  refreshStatus,
  updateAdvancedConfig,
  setAppRouting,
  toggleAppPackage,
}: SettingsActionDeps) {
  const [settings, setSettings] = useState<ProxySettingsResponse>(INITIAL_PROXY_SETTINGS);
  const [savingAdvanced, setSavingAdvanced] = useState(false);
  const [savingAppRouting, setSavingAppRouting] = useState(false);

  const applySettings = useCallback((next: ProxySettingsResponse | null | undefined) => {
    if (!next?.advanced) return;
    setSettings({
      advanced: next.advanced,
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
        await refreshStatus();
        if (mountedRef.current) {
          pushToast('网络配置已保存并应用', 'success');
        }
      } catch (err) {
        await refreshStatus().catch(() => null);
        if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
      } finally {
        if (mountedRef.current) setSavingAdvanced(false);
      }
    },
    [applySettings, mountedRef, pushToast, refreshStatus, triggerHaptic, updateAdvancedConfig],
  );

  const handleSetAppRouting = useCallback(
    async (params: SetAppRoutingParams, toastMessage?: string) => {
      void triggerHaptic('click');
      setSavingAppRouting(true);
      try {
        const res = await setAppRouting(params);
        if (!mountedRef.current) return;
        applySettings(res);
        await refreshStatus();
        if (mountedRef.current && toastMessage) {
          pushToast(toastMessage, 'success');
        }
      } catch (err) {
        if (mountedRef.current) pushToast(formatProxyError(err), 'danger');
      } finally {
        if (mountedRef.current) setSavingAppRouting(false);
      }
    },
    [applySettings, mountedRef, pushToast, refreshStatus, setAppRouting, triggerHaptic],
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
    savingAppRouting,
    applySettings,
    handleUpdateAdvancedConfig,
    handleSetAppRouting,
    handleToggleAppPackage,
  };
}
