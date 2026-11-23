/**
 * OpenClash / trusted Wi-Fi smart environment auto-toggle settings card (340dp drawer safe).
 */

import { Badge, Button, Card, Input, SettingRow, Switch } from '@pochita/ui';
import { Plus, Radar, RefreshCw, Save, Wifi } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import type {
  SmartToggleConfig,
  SmartToggleRuntimeState,
  UpdateSmartToggleParams,
} from '../types.ts';
import { envBadgeSpec, LAN_POLICY_TOGGLES, parseSsidList } from './settingsMeta.ts';

/** Props for {@link SmartToggleCard}. */
export interface SmartToggleCardProps {
  smartToggle: SmartToggleConfig;
  smartState: SmartToggleRuntimeState;
  busy?: boolean;
  saving?: boolean;
  evaluating?: boolean;
  onUpdateSmartToggle: (
    patch: UpdateSmartToggleParams,
    toastMessage?: string,
  ) => Promise<void> | void;
  onEvaluateSmartToggle: () => Promise<void> | void;
}

/**
 * Renders the OpenClash & trusted Wi-Fi smart proxy auto-toggle configuration card.
 */
export function SmartToggleCard({
  smartToggle,
  smartState,
  busy = false,
  saving = false,
  evaluating = false,
  onUpdateSmartToggle,
  onEvaluateSmartToggle,
}: SmartToggleCardProps) {
  const [ssidInput, setSsidInput] = useState(smartToggle.trustedSsids.join(', '));
  const [portInput, setPortInput] = useState(String(smartToggle.openclashPort));
  const [portError, setPortError] = useState<string | null>(null);

  const savedSsidText = useMemo(
    () => smartToggle.trustedSsids.join(', '),
    [smartToggle.trustedSsids],
  );

  useEffect(() => {
    setSsidInput(savedSsidText);
  }, [savedSsidText]);

  useEffect(() => {
    setPortInput(String(smartToggle.openclashPort));
    setPortError(null);
  }, [smartToggle.openclashPort]);

  const badge = envBadgeSpec(smartState.environment);
  const currentSsid = smartState.currentSsid?.trim() ?? '';
  const parsedSsids = useMemo(() => parseSsidList(ssidInput), [ssidInput]);
  const canAddCurrentWifi = currentSsid.length > 0 && !parsedSsids.includes(currentSsid);
  const parsedPort = Number(portInput.trim());
  const isDirty =
    parsedSsids.join('\0') !== smartToggle.trustedSsids.join('\0') ||
    portInput.trim() !== String(smartToggle.openclashPort);
  const disabled = busy || saving;

  const handleSaveRules = () => {
    if (!Number.isInteger(parsedPort) || parsedPort < 1 || parsedPort > 65535) {
      setPortError('OpenClash 端口需在 1–65535 之间');
      return;
    }
    setPortError(null);
    void onUpdateSmartToggle(
      { trustedSsids: parsedSsids, openclashPort: parsedPort },
      '智能环境切换规则已保存',
    );
  };

  const handleAddCurrentWifi = () => {
    if (!canAddCurrentWifi) return;
    const nextSsids = [...parsedSsids, currentSsid];
    setSsidInput(nextSsids.join(', '));
    void onUpdateSmartToggle({ trustedSsids: nextSsids }, `已将「${currentSsid}」加入受信任 Wi-Fi`);
  };

  return (
    <Card className="flex flex-col gap-2.5 p-3">
      <div className="flex items-center justify-between gap-2">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <Radar className="size-4 shrink-0 text-[var(--accent)]" aria-hidden="true" />
          <div className="min-w-0">
            <span className="block truncate text-xs font-semibold text-[var(--text-primary)]">
              智能环境切换
            </span>
            <p className="truncate text-[11px] text-[var(--text-secondary)]">
              OpenClash / 家庭 Wi-Fi 感知
            </p>
          </div>
        </div>
        <Switch
          checked={smartToggle.enabled}
          disabled={disabled}
          onCheckedChange={(enabled) =>
            void onUpdateSmartToggle(
              { enabled },
              enabled ? '已开启智能环境切换' : '已关闭智能环境切换',
            )
          }
          aria-label="启用智能环境切换"
        />
      </div>

      <div className="flex flex-wrap items-center gap-1.5">
        <Badge variant={badge.variant} dot>
          {badge.label}
        </Badge>
        {smartState.autoPaused ? <Badge variant="warning">已自动暂停</Badge> : null}
        {currentSsid ? (
          <Badge variant="neutral" className="max-w-full truncate">
            <Wifi className="mr-1 size-3 shrink-0" />
            <span className="truncate">{currentSsid}</span>
          </Badge>
        ) : null}
      </div>

      <div className="flex flex-col gap-1.5">
        <div className="flex items-center justify-between gap-2">
          <span className="text-[11px] font-medium text-[var(--text-secondary)]">
            受信任 Wi-Fi（逗号分隔）
          </span>
          {canAddCurrentWifi ? (
            <Button
              size="sm"
              variant="secondary"
              disabled={disabled}
              aria-label={`将当前 Wi-Fi ${currentSsid} 加入受信任列表`}
              onClick={handleAddCurrentWifi}
            >
              <Plus className="size-3" />
              <span>加入当前 Wi-Fi</span>
            </Button>
          ) : null}
        </div>
        <Input
          placeholder="如：HomeWifi-5G, Lab-LAN"
          value={ssidInput}
          disabled={disabled}
          onChange={(e) => setSsidInput(e.target.value)}
          aria-label="受信任 Wi-Fi SSID 列表"
        />
      </div>

      <div className="pochita-divider" />

      <SettingRow
        variant="plain"
        title="OpenClash 网关探测"
        description="连接 Wi-Fi 时探测默认网关 OpenClash API"
        control={
          <Switch
            checked={smartToggle.probeOpenclash}
            disabled={disabled}
            onCheckedChange={(probeOpenclash) => void onUpdateSmartToggle({ probeOpenclash })}
            aria-label="开启 OpenClash 网关探测"
          />
        }
      />

      <div className="flex items-center justify-between gap-2">
        <span className="text-[11px] text-[var(--text-secondary)]">OpenClash 控制端口</span>
        <div className="w-24 shrink-0">
          <Input
            mono
            inputMode="numeric"
            value={portInput}
            disabled={disabled}
            onChange={(e) => {
              setPortInput(e.target.value);
              if (portError) setPortError(null);
            }}
            aria-label="OpenClash 控制端口"
          />
        </div>
      </div>
      {portError ? (
        <p role="alert" className="text-[11px] text-[var(--danger)]">
          {portError}
        </p>
      ) : null}

      <div className="pochita-divider" />

      {LAN_POLICY_TOGGLES.map((item) => (
        <SettingRow
          key={item.key}
          variant="plain"
          title={item.title}
          description={item.description}
          control={
            <Switch
              checked={smartToggle[item.key]}
              disabled={disabled}
              onCheckedChange={(val) => void onUpdateSmartToggle({ [item.key]: val })}
              aria-label={item.ariaLabel}
            />
          }
        />
      ))}

      <div className="flex items-center gap-2 pt-0.5">
        <Button
          size="sm"
          variant="secondary"
          className="flex-1"
          disabled={busy || evaluating}
          aria-label="立即检测当前网络环境"
          onClick={() => void onEvaluateSmartToggle()}
        >
          <RefreshCw className={evaluating ? 'size-3.5 animate-spin' : 'size-3.5'} />
          <span>{evaluating ? '检测中...' : '立即检测'}</span>
        </Button>
        <Button
          size="sm"
          variant="pill"
          className="flex-1"
          disabled={disabled || !isDirty}
          aria-label="保存智能环境切换配置"
          onClick={handleSaveRules}
        >
          <Save className="size-3.5" />
          <span>{saving ? '保存中...' : '保存规则'}</span>
        </Button>
      </div>
    </Card>
  );
}
