/**
 * Settings tab for KernelSU Manager WebUI combining Mihomo core updater, per-app split-tunneling,
 * network & performance tuning, and safe network state reset.
 */

import { Button, Card, ThemeSwitcher } from '@gojona/ui';
import { Palette, RotateCcw, ShieldAlert } from 'lucide-react';
import type {
  CheckCoreUpdateParams,
  CoreUpdateStatusResponse,
  ProxySettingsResponse,
  ProxyStatusResponse,
  SetAppRoutingParams,
  StartCoreUpdateParams,
  UpdateAdvancedConfigParams,
} from '../types.ts';
import { AdvancedProxyCard } from './AdvancedProxyCard.tsx';
import { AppRoutingCard } from './AppRoutingCard.tsx';
import { CoreUpdateCard } from './CoreUpdateCard.tsx';

/** Props for {@link SettingsTab}. */
export interface SettingsTabProps {
  status: ProxyStatusResponse;
  settings: ProxySettingsResponse;
  coreUpdateStatus: CoreUpdateStatusResponse | null;
  checkingCoreUpdate: boolean;
  startingCoreUpdate: boolean;
  rollingBackCore: boolean;
  restoringCore: boolean;
  foregroundPackage?: string | null;
  busy?: boolean;
  savingAdvanced?: boolean;
  savingAppRouting?: boolean;
  onCheckCoreUpdate: (params: CheckCoreUpdateParams) => Promise<void> | void;
  onStartCoreUpdate: (params: StartCoreUpdateParams) => Promise<void> | void;
  onRollbackCore: () => Promise<void> | void;
  onRestoreBundledCore: () => Promise<void> | void;
  onUpdateAdvancedConfig: (patch: UpdateAdvancedConfigParams) => Promise<void> | void;
  onSetAppRouting: (params: SetAppRoutingParams, toastMessage?: string) => Promise<void> | void;
  onRollbackNetwork: () => void;
}

/**
 * Renders the Settings tab (`设置`) inside KernelSU Manager WebUI.
 */
export function SettingsTab({
  status,
  settings,
  coreUpdateStatus,
  checkingCoreUpdate,
  startingCoreUpdate,
  rollingBackCore,
  restoringCore,
  foregroundPackage = null,
  busy = false,
  savingAdvanced = false,
  savingAppRouting = false,
  onCheckCoreUpdate,
  onStartCoreUpdate,
  onRollbackCore,
  onRestoreBundledCore,
  onUpdateAdvancedConfig,
  onSetAppRouting,
  onRollbackNetwork,
}: SettingsTabProps) {
  return (
    <div className="pochita-adaptive-grid">
      <CoreUpdateCard
        status={status}
        updateStatus={coreUpdateStatus}
        checking={checkingCoreUpdate}
        starting={startingCoreUpdate}
        rollingBack={rollingBackCore}
        restoring={restoringCore}
        onCheckUpdate={onCheckCoreUpdate}
        onStartUpdate={onStartCoreUpdate}
        onRollback={onRollbackCore}
        onRestoreBundled={onRestoreBundledCore}
      />

      <AppRoutingCard
        appRouting={settings.appRouting}
        foregroundPackage={foregroundPackage}
        busy={busy}
        saving={savingAppRouting}
        onSetAppRouting={onSetAppRouting}
      />

      <AdvancedProxyCard
        advanced={settings.advanced}
        busy={busy}
        saving={savingAdvanced}
        onUpdateAdvancedConfig={onUpdateAdvancedConfig}
      />

      <Card className="flex flex-col gap-2.5 p-3.5">
        <div className="flex items-center gap-2">
          <Palette className="size-4 shrink-0 text-[var(--accent)]" aria-hidden="true" />
          <div className="min-w-0">
            <span className="block truncate text-xs font-semibold text-[var(--text-primary)]">
              外观与主题
            </span>
            <p className="truncate text-[11px] text-[var(--text-secondary)]">
              切换管理页配色风格与深浅色模式
            </p>
          </div>
        </div>
        <ThemeSwitcher compact />
      </Card>

      <Card className="flex flex-col gap-2.5 p-3.5">
        <div className="flex items-center gap-2">
          <ShieldAlert className="size-4 shrink-0 text-[var(--danger)]" aria-hidden="true" />
          <span className="text-xs font-semibold text-[var(--text-primary)]">网络状态重置</span>
        </div>
        <p className="text-[11px] leading-relaxed text-[var(--text-secondary)]">
          如果遇到断网、规则异常或与其他代理工具冲突，点击下方按钮可立即停止代理并清理所有自定义转发规则，恢复手机默认网络。
        </p>
        <Button
          variant="danger"
          size="md"
          className="w-full"
          disabled={busy}
          aria-label="停止代理并恢复手机默认网络"
          onClick={onRollbackNetwork}
        >
          <RotateCcw className="size-3.5" />
          <span>停止代理并恢复默认网络</span>
        </Button>
      </Card>
    </div>
  );
}
