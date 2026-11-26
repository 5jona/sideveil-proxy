/**
 * Advanced Mihomo network & performance configuration card with user-friendly Chinese copy.
 */

import {
  Badge,
  Button,
  Card,
  FilterChips,
  Input,
  SegmentedControl,
  SettingRow,
  Switch,
} from '@gojona/ui';
import { RotateCw, Sliders } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { CoreLogLevel, ProxyAdvancedConfig, UpdateAdvancedConfigParams } from '../types.ts';
import {
  ADVANCED_TOGGLES,
  DNS_MODE_OPTIONS,
  LOG_LEVEL_OPTIONS,
  QUIC_MODE_OPTIONS,
  TUN_STACK_OPTIONS,
} from './settingsMeta.ts';

/** Props for {@link AdvancedProxyCard}. */
export interface AdvancedProxyCardProps {
  advanced: ProxyAdvancedConfig;
  busy?: boolean;
  saving?: boolean;
  onUpdateAdvancedConfig: (patch: UpdateAdvancedConfigParams) => Promise<void> | void;
}

/**
 * Renders Mihomo network & performance options with explicit save-and-apply action.
 */
export function AdvancedProxyCard({
  advanced,
  busy = false,
  saving = false,
  onUpdateAdvancedConfig,
}: AdvancedProxyCardProps) {
  const [draft, setDraft] = useState<ProxyAdvancedConfig>(advanced);
  const [portText, setPortText] = useState(String(advanced.mixedPort));
  const [portError, setPortError] = useState<string | null>(null);

  useEffect(() => {
    setDraft(advanced);
    setPortText(String(advanced.mixedPort));
    setPortError(null);
  }, [advanced]);

  const parsedPort = Number(portText.trim());
  const isDirty =
    draft.ipv6 !== advanced.ipv6 ||
    draft.tunStack !== advanced.tunStack ||
    draft.quicMode !== advanced.quicMode ||
    draft.unifiedDelay !== advanced.unifiedDelay ||
    draft.tcpConcurrent !== advanced.tcpConcurrent ||
    draft.dnsEnhancedMode !== advanced.dnsEnhancedMode ||
    draft.sniffEnabled !== advanced.sniffEnabled ||
    draft.allowLan !== advanced.allowLan ||
    draft.logLevel !== advanced.logLevel ||
    portText.trim() !== String(advanced.mixedPort);

  const disabled = busy || saving;

  const handleApply = () => {
    if (!Number.isInteger(parsedPort) || parsedPort < 1024 || parsedPort > 65535) {
      setPortError('本地代理端口需在 1024–65535 之间');
      return;
    }
    setPortError(null);
    void onUpdateAdvancedConfig({
      ...draft,
      mixedPort: parsedPort,
    });
  };

  return (
    <Card className="flex flex-col gap-3 p-3.5">
      <div className="flex items-center justify-between gap-2">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <Sliders className="size-4 shrink-0 text-[var(--accent)]" aria-hidden="true" />
          <div className="min-w-0">
            <span className="block truncate text-xs font-semibold text-[var(--text-primary)]">
              网络与性能选项
            </span>
            <p className="truncate text-[11px] text-[var(--text-secondary)]">
              代理协议栈、DNS 与连接调优参数
            </p>
          </div>
        </div>
        {isDirty ? <Badge variant="warning">待保存</Badge> : null}
      </div>

      <div className="flex flex-col gap-1.5">
        <span className="text-[11px] font-medium text-[var(--text-secondary)]">
          TUN 转发模式（推荐 Mixed）
        </span>
        <SegmentedControl
          options={TUN_STACK_OPTIONS}
          value={draft.tunStack}
          onValueChange={(tunStack) => setDraft((prev) => ({ ...prev, tunStack }))}
          size="sm"
          fullWidth
          ariaLabel="TUN 转发模式选择"
        />
      </div>

      <div className="flex flex-col gap-1.5">
        <span className="text-[11px] font-medium text-[var(--text-secondary)]">
          QUIC (UDP/443) 策略
        </span>
        <SegmentedControl
          options={QUIC_MODE_OPTIONS}
          value={draft.quicMode}
          onValueChange={(quicMode) => setDraft((prev) => ({ ...prev, quicMode }))}
          size="sm"
          fullWidth
          ariaLabel="QUIC 协议处理策略选择"
        />
        <p className="text-[11px] leading-snug text-[var(--text-secondary)]">
          推荐拦截 QUIC，让 YouTube 和 Play 商店自动回退到更稳定的 TCP 通道，减少视频断流。
        </p>
      </div>

      <div className="flex flex-col gap-1.5">
        <span className="text-[11px] font-medium text-[var(--text-secondary)]">DNS 解析模式</span>
        <SegmentedControl
          options={DNS_MODE_OPTIONS}
          value={draft.dnsEnhancedMode}
          onValueChange={(dnsEnhancedMode) => setDraft((prev) => ({ ...prev, dnsEnhancedMode }))}
          size="sm"
          fullWidth
          ariaLabel="DNS 解析模式选择"
        />
      </div>

      <div className="pochita-divider" />

      {ADVANCED_TOGGLES.map((item) => (
        <SettingRow
          key={item.key}
          variant="plain"
          title={item.title}
          description={item.description}
          control={
            <Switch
              checked={draft[item.key]}
              disabled={disabled}
              onCheckedChange={(checked) => setDraft((prev) => ({ ...prev, [item.key]: checked }))}
              aria-label={item.ariaLabel}
            />
          }
        />
      ))}

      <div className="pochita-divider" />

      <div className="flex items-center justify-between gap-2">
        <div className="min-w-0">
          <span className="block text-xs font-medium text-[var(--text-primary)]">本地代理端口</span>
          <span className="mt-0.5 block text-[11px] leading-snug text-[var(--text-secondary)]">
            HTTP / SOCKS5 混合监听（1024–65535）
          </span>
        </div>
        <div className="w-24 shrink-0">
          <Input
            mono
            inputMode="numeric"
            value={portText}
            disabled={disabled}
            onChange={(e) => {
              setPortText(e.target.value);
              if (portError) setPortError(null);
            }}
            aria-label="本地代理端口"
          />
        </div>
      </div>
      {portError ? (
        <p role="alert" className="text-[11px] leading-snug text-[var(--danger)]">
          {portError}
        </p>
      ) : null}

      <div className="flex flex-col gap-1.5">
        <span className="text-[11px] font-medium text-[var(--text-secondary)]">内核日志级别</span>
        <FilterChips<CoreLogLevel>
          options={LOG_LEVEL_OPTIONS}
          selected={draft.logLevel}
          onChange={(logLevel: CoreLogLevel) => setDraft((prev) => ({ ...prev, logLevel }))}
          ariaLabel="内核日志级别选择"
        />
      </div>

      <Button
        variant="primary"
        size="md"
        className="w-full"
        disabled={disabled || !isDirty}
        aria-label="保存网络配置并重新应用"
        onClick={handleApply}
      >
        <RotateCw className={saving ? 'size-3.5 animate-spin' : 'size-3.5'} />
        <span>{saving ? '正在保存并应用...' : '保存并应用'}</span>
      </Button>
    </Card>
  );
}
