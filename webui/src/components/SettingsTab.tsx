/**
 * Settings tab providing routing mode selection (`tun` / `local`), fallback recovery trigger,
 * per-app split-tunneling, smart environment auto-toggle, advanced Mihomo core tuning, and
 * manual emergency network rollback.
 */

import {
  Badge,
  Button,
  Card,
  SegmentedControl,
  type SegmentedControlOption,
  SettingRow,
} from '@gojona/ui';
import { RotateCcw, RotateCw, ShieldAlert } from 'lucide-react';
import { isEffectiveTunMode } from '../statusHelpers.ts';
import type {
  ProxySettingsResponse,
  ProxyStatusResponse,
  RoutingMode,
  SetAppRoutingParams,
  UpdateAdvancedConfigParams,
  UpdateSmartToggleParams,
} from '../types.ts';
import { AdvancedProxyCard } from './AdvancedProxyCard.tsx';
import { AppRoutingCard } from './AppRoutingCard.tsx';
import { SmartToggleCard } from './SmartToggleCard.tsx';

const ROUTING_MODE_OPTIONS: readonly SegmentedControlOption<RoutingMode>[] = [
  { value: 'tun', label: 'TUN 透明接管' },
  { value: 'local', label: '纯本地代理端口' },
];

/** Props for {@link SettingsTab}. */
export interface SettingsTabProps {
  status: ProxyStatusResponse;
  settings: ProxySettingsResponse;
  foregroundPackage?: string | null;
  busy?: boolean;
  savingAdvanced?: boolean;
  savingSmartToggle?: boolean;
  savingAppRouting?: boolean;
  evaluatingSmart?: boolean;
  onChangeRoutingMode: (routingMode: RoutingMode) => void;
  onRetryTun?: () => void;
  onUpdateAdvancedConfig: (patch: UpdateAdvancedConfigParams) => Promise<void> | void;
  onUpdateSmartToggle: (
    patch: UpdateSmartToggleParams,
    toastMessage?: string,
  ) => Promise<void> | void;
  onEvaluateSmartToggle: () => Promise<void> | void;
  onSetAppRouting: (params: SetAppRoutingParams, toastMessage?: string) => Promise<void> | void;
  onRollbackNetwork: () => void;
}

/**
 * Renders the proxy routing, per-app split-tunneling, smart toggle, advanced core, and recovery tab.
 */
export function SettingsTab({
  status,
  settings,
  foregroundPackage = null,
  busy = false,
  savingAdvanced = false,
  savingSmartToggle = false,
  savingAppRouting = false,
  evaluatingSmart = false,
  onChangeRoutingMode,
  onRetryTun,
  onUpdateAdvancedConfig,
  onUpdateSmartToggle,
  onEvaluateSmartToggle,
  onSetAppRouting,
  onRollbackNetwork,
}: SettingsTabProps) {
  const isFallback = status.running && status.fallbackActive;
  const routingBadge = isFallback
    ? { label: 'TUN 回退本地', variant: 'warning' as const }
    : status.routingMode === 'tun'
      ? { label: 'TUN 透明接管', variant: 'accent' as const }
      : { label: '纯本地代理端口', variant: 'neutral' as const };

  return (
    <div className="flex flex-col gap-2.5">
      <Card className="flex flex-col gap-2.5 p-3">
        <div className="flex items-center justify-between gap-2">
          <span className="text-xs font-semibold text-[var(--text-primary)]">路由接管模式</span>
          <Badge variant={routingBadge.variant}>{routingBadge.label}</Badge>
        </div>

        <SegmentedControl
          options={ROUTING_MODE_OPTIONS}
          value={status.routingMode}
          onValueChange={onChangeRoutingMode}
          size="sm"
          fullWidth
          ariaLabel="路由接管模式切换"
        />

        {isFallback && onRetryTun ? (
          <Button
            size="sm"
            variant="secondary"
            disabled={busy}
            aria-label="重新尝试激活 TUN 透明路由"
            onClick={onRetryTun}
          >
            <RotateCw className="size-3.5" />
            <span>重试激活 TUN 透明接管</span>
          </Button>
        ) : null}

        <p className="text-[11px] leading-relaxed text-[var(--text-secondary)]">
          防断网机制：采用独立路由表 + 崩溃自动回滚 + 自动放行局域网 / SSH / 私有
          DNS，确保代理进程重启或切换配置时永不锁死宿主机网络。
        </p>
      </Card>

      <AppRoutingCard
        appRouting={settings.appRouting}
        tunEffective={isEffectiveTunMode(status)}
        foregroundPackage={foregroundPackage}
        busy={busy}
        saving={savingAppRouting}
        onSetAppRouting={onSetAppRouting}
      />

      <SmartToggleCard
        smartToggle={settings.smartToggle}
        smartState={settings.smartState}
        busy={busy}
        saving={savingSmartToggle}
        evaluating={evaluatingSmart}
        onUpdateSmartToggle={onUpdateSmartToggle}
        onEvaluateSmartToggle={onEvaluateSmartToggle}
      />

      <AdvancedProxyCard
        advanced={settings.advanced}
        busy={busy}
        saving={savingAdvanced}
        onUpdateAdvancedConfig={onUpdateAdvancedConfig}
      />

      <Card className="flex flex-col gap-2 p-3">
        <SettingRow
          variant="plain"
          title="Mihomo 内核状态"
          description={
            status.coreVersion ??
            (status.coreAvailable ? 'Mihomo 内核已就绪（未启动）' : '未检测到内核二进制文件')
          }
          control={
            <Badge variant={status.coreAvailable ? 'success' : 'warning'} dot>
              {status.coreAvailable ? '已就绪' : '未就绪'}
            </Badge>
          }
        />
        <div className="pochita-divider" />
        <SettingRow
          variant="plain"
          title="本地代理端口"
          description="HTTP / SOCKS5 混合监听端点"
          control={
            <Badge variant="neutral" className="font-mono">
              127.0.0.1:{status.mixedPort}
            </Badge>
          }
        />
      </Card>

      <Card className="flex flex-col gap-2.5 p-3">
        <div className="flex items-center gap-2">
          <ShieldAlert className="size-4 shrink-0 text-[var(--danger)]" />
          <span className="text-xs font-semibold text-[var(--text-primary)]">网络应急安全保护</span>
        </div>
        <p className="text-[11px] leading-relaxed text-[var(--text-secondary)]">
          若遇到极端网络拥塞或路由冲突，点击下方按钮可立即停止代理内核并清空全部自定义路由表与虚拟网卡规则。
        </p>
        <Button
          variant="danger"
          size="md"
          className="w-full"
          disabled={busy}
          aria-label="紧急停止代理并手动回滚恢复宿主机网络"
          onClick={onRollbackNetwork}
        >
          <RotateCcw className="size-3.5" />
          <span>紧急恢复网络（手动回滚）</span>
        </Button>
      </Card>
    </div>
  );
}
