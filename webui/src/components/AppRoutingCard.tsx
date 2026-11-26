/**
 * Per-application split-tunneling configuration card (`off` / `bypass` / `allowlist`)
 * for pure TUN transparent proxy mode.
 */

import { Badge, Button, Card, Input, SegmentedControl, StatusBanner } from '@gojona/ui';
import { Layers, Plus, X } from 'lucide-react';
import { useState } from 'react';
import { isValidPackageName } from '../appRoutingHelpers.ts';
import type { AppRoutingConfig, AppRoutingMode, SetAppRoutingParams } from '../types.ts';
import { APP_ROUTING_MODE_OPTIONS } from './settingsMeta.ts';

function modeSummary(mode: AppRoutingMode): {
  badge: string;
  variant: 'neutral' | 'accent' | 'warning';
  hint: string;
} {
  if (mode === 'bypass') {
    return {
      badge: '排除直连',
      variant: 'accent',
      hint: '下方列表中的应用将不经过代理直接联网，其余应用正常代理。',
    };
  }
  if (mode === 'allowlist') {
    return {
      badge: '仅代理选中',
      variant: 'warning',
      hint: '仅下方列表中的应用走代理，手机其余所有应用均直接联网。',
    };
  }
  return {
    badge: '全部应用',
    variant: 'neutral',
    hint: '当前未单独排除应用，手机所有应用统一按上方代理模式联网。',
  };
}

/** Props for {@link AppRoutingCard}. */
export interface AppRoutingCardProps {
  appRouting: AppRoutingConfig;
  foregroundPackage?: string | null;
  busy?: boolean;
  saving?: boolean;
  onSetAppRouting: (params: SetAppRoutingParams, toastMessage?: string) => Promise<void> | void;
}

/**
 * Renders the per-app split-tunneling mode selector and manageable Android package chip list.
 */
export function AppRoutingCard({
  appRouting,
  foregroundPackage = null,
  busy = false,
  saving = false,
  onSetAppRouting,
}: AppRoutingCardProps) {
  const [pkgInput, setPkgInput] = useState('');
  const [pkgError, setPkgError] = useState<string | null>(null);

  const disabled = busy || saving;
  const meta = modeSummary(appRouting.mode);
  const fgPkg = foregroundPackage?.trim() ?? '';
  const canQuickAddForeground =
    fgPkg.length > 0 && isValidPackageName(fgPkg) && !appRouting.packages.includes(fgPkg);

  const handleModeChange = (mode: AppRoutingMode) => {
    if (mode === appRouting.mode || disabled) return;
    const label =
      mode === 'off'
        ? '已切换为全部应用走代理'
        : mode === 'bypass'
          ? '已切换为排除列表直连'
          : '已切换为仅代理选中应用';
    void onSetAppRouting({ mode, packages: appRouting.packages }, label);
  };

  const addPackageInternal = (pkg: string) => {
    const nextMode: AppRoutingMode = appRouting.mode === 'off' ? 'bypass' : appRouting.mode;
    const nextPackages = [...appRouting.packages, pkg];
    void onSetAppRouting({ mode: nextMode, packages: nextPackages }, `已添加 ${pkg} 到应用列表`);
  };

  const handleAddPackage = () => {
    const trimmed = pkgInput.trim();
    if (!trimmed) return;
    if (!isValidPackageName(trimmed)) {
      setPkgError('请输入标准 Android 应用包名（如 com.example.bank）');
      return;
    }
    if (appRouting.packages.includes(trimmed)) {
      setPkgError('该应用包名已在列表中');
      return;
    }
    setPkgError(null);
    setPkgInput('');
    addPackageInternal(trimmed);
  };

  const handleRemovePackage = (target: string) => {
    if (disabled) return;
    const nextPackages = appRouting.packages.filter((pkg) => pkg !== target);
    void onSetAppRouting(
      { mode: appRouting.mode, packages: nextPackages },
      `已从应用列表移除 ${target}`,
    );
  };

  return (
    <Card className="flex flex-col gap-2.5 p-3.5">
      <div className="flex items-center justify-between gap-2">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <Layers className="size-4 shrink-0 text-[var(--accent)]" aria-hidden="true" />
          <div className="min-w-0">
            <span className="block truncate text-xs font-semibold text-[var(--text-primary)]">
              分应用代理
            </span>
            <p className="truncate text-[11px] text-[var(--text-secondary)]">
              指定某些 App 绕过代理或仅代理指定 App
            </p>
          </div>
        </div>
        <Badge variant={meta.variant} className="shrink-0">
          {meta.badge}
        </Badge>
      </div>

      <SegmentedControl
        options={APP_ROUTING_MODE_OPTIONS}
        value={appRouting.mode}
        onValueChange={handleModeChange}
        size="sm"
        fullWidth
        ariaLabel="分应用代理模式选择"
      />

      <p className="text-[11px] leading-relaxed text-[var(--text-secondary)]">{meta.hint}</p>

      {appRouting.mode === 'allowlist' && appRouting.packages.length === 0 ? (
        <StatusBanner
          tone="warning"
          title="尚未添加需要代理的应用"
          description="当前列表为空，所有应用都会直接联网；请添加至少一个包名，或切回「全部应用 / 排除直连」。"
        />
      ) : null}

      {canQuickAddForeground ? (
        <div className="flex items-center justify-between gap-2 rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-2.5 py-1.5">
          <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-[var(--text-secondary)]">
            前台：{fgPkg}
          </span>
          <Button
            size="sm"
            variant="secondary"
            disabled={disabled}
            aria-label={`将当前前台应用 ${fgPkg} 加入分流列表`}
            onClick={() => addPackageInternal(fgPkg)}
          >
            <Plus className="size-3" />
            <span>加入当前应用</span>
          </Button>
        </div>
      ) : null}

      <div className="flex items-center gap-1.5">
        <div className="min-w-0 flex-1">
          <Input
            mono
            value={pkgInput}
            disabled={disabled}
            placeholder="输入应用包名（如 com.example.bank）"
            aria-label="新增分流应用包名"
            onChange={(e) => {
              setPkgInput(e.target.value);
              if (pkgError) setPkgError(null);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                handleAddPackage();
              }
            }}
          />
        </div>
        <Button
          size="sm"
          variant="pill"
          disabled={disabled || pkgInput.trim().length === 0}
          aria-label="添加应用包名到分流列表"
          onClick={handleAddPackage}
        >
          <Plus className="size-3.5" />
          <span>添加</span>
        </Button>
      </div>

      {pkgError ? (
        <p role="alert" className="text-[11px] text-[var(--danger)]">
          {pkgError}
        </p>
      ) : null}

      {appRouting.packages.length > 0 ? (
        <ul className="flex flex-wrap gap-1.5" aria-label="已配置分流应用列表">
          {appRouting.packages.map((pkg) => (
            <li
              key={pkg}
              className="inline-flex max-w-full items-center gap-1 rounded-full border border-[var(--border-hairline)] bg-[var(--surface-elevated)] py-1 pr-1.5 pl-2.5 text-[11px] text-[var(--text-primary)]"
            >
              <span className="truncate font-mono" title={pkg}>
                {pkg}
              </span>
              <button
                type="button"
                disabled={disabled}
                aria-label={`移除应用 ${pkg}`}
                onClick={() => handleRemovePackage(pkg)}
                className="flex size-5 shrink-0 cursor-pointer items-center justify-center rounded-full text-[var(--text-secondary)] hover:bg-[var(--surface-card)] hover:text-[var(--danger)] disabled:opacity-50"
              >
                <X className="size-3" />
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-[11px] text-[var(--text-secondary)]">
          暂无已添加包名，添加后在「排除直连」或「仅代理选中」模式下立即生效。
        </p>
      )}
    </Card>
  );
}
