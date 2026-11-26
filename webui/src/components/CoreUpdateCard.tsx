/**
 * Mihomo core version management and online updater card supporting Stable/Alpha channels,
 * proxy-assisted download, optional GitHub mirror prefix, live progress bar, rollback,
 * and bundled core restore.
 */

import {
  Badge,
  Button,
  Card,
  cn,
  Input,
  ProgressBar,
  SegmentedControl,
  SettingRow,
  StatusBanner,
  Switch,
} from '@gojona/ui';
import { ChevronDown, ChevronUp, Cpu, History, RefreshCw, RotateCcw } from 'lucide-react';
import { useState } from 'react';
import {
  computeCoreUpdatePercent,
  formatCheckedTime,
  formatCoreUpdatePhaseLabel,
  isCoreUpdateActive,
} from '../connectivityHelpers.ts';
import type {
  CheckCoreUpdateParams,
  CoreUpdateChannel,
  CoreUpdateStatusResponse,
  ProxyStatusResponse,
  StartCoreUpdateParams,
} from '../types.ts';
import { CoreUpdateReleaseBox } from './CoreUpdateReleaseBox.tsx';
import { CORE_CHANNEL_OPTIONS } from './settingsMeta.ts';

/** Props for {@link CoreUpdateCard}. */
export interface CoreUpdateCardProps {
  status: ProxyStatusResponse;
  updateStatus: CoreUpdateStatusResponse | null;
  checking: boolean;
  starting: boolean;
  rollingBack: boolean;
  restoring: boolean;
  onCheckUpdate: (params: CheckCoreUpdateParams) => Promise<void> | void;
  onStartUpdate: (params: StartCoreUpdateParams) => Promise<void> | void;
  onRollback: () => Promise<void> | void;
  onRestoreBundled: () => Promise<void> | void;
}

/**
 * Renders the Mihomo core update & version management card in KernelSU Manager Settings.
 */
export function CoreUpdateCard({
  status,
  updateStatus,
  checking,
  starting,
  rollingBack,
  restoring,
  onCheckUpdate,
  onStartUpdate,
  onRollback,
  onRestoreBundled,
}: CoreUpdateCardProps) {
  const [channel, setChannel] = useState<CoreUpdateChannel>(
    () => updateStatus?.channel ?? 'stable',
  );
  const [useProxy, setUseProxy] = useState(true);
  const [mirrorOpen, setMirrorOpen] = useState(false);
  const [mirrorPrefix, setMirrorPrefix] = useState('');

  const info = updateStatus?.info;
  const phase = updateStatus?.phase ?? 'idle';
  const active = isCoreUpdateActive(phase);
  const busyAny = active || checking || starting || rollingBack || restoring;

  const currentVersion = info?.currentVersion ?? status.coreVersion ?? '未知版本';
  const bundledVersion = info?.bundledVersion;
  const usingOverride = Boolean(info?.usingOverride);
  const hasBackup = Boolean(info?.hasBackup);
  const infoMatchesChannel = info?.channel === channel;
  const hasNewVersion = Boolean(infoMatchesChannel && info?.updateAvailable && info?.latestVersion);
  const checkedTimeLabel = infoMatchesChannel ? formatCheckedTime(info?.checkedAtMs) : null;
  const showUpToDate = Boolean(checkedTimeLabel && !hasNewVersion && phase === 'idle');
  const progressPercent = computeCoreUpdatePercent(
    updateStatus?.downloadedBytes ?? 0,
    updateStatus?.totalBytes,
  );
  const trimmedMirror = mirrorPrefix.trim();

  const handleCheck = () => {
    void onCheckUpdate({
      channel,
      useProxy,
      ...(trimmedMirror ? { mirrorPrefix: trimmedMirror } : {}),
    });
  };

  const handleDownloadAndApply = () => {
    void onStartUpdate({
      channel,
      useProxy,
      ...(trimmedMirror ? { mirrorPrefix: trimmedMirror } : {}),
      ...(infoMatchesChannel && info?.downloadUrl ? { downloadUrl: info.downloadUrl } : {}),
      ...(infoMatchesChannel && info?.assetName ? { assetName: info.assetName } : {}),
      ...(infoMatchesChannel && info?.latestVersion ? { targetVersion: info.latestVersion } : {}),
      ...(infoMatchesChannel && info?.sha256 ? { sha256: info.sha256 } : {}),
    });
  };

  return (
    <Card className="flex flex-col gap-3 p-3.5">
      <div className="flex items-start justify-between gap-2">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <Cpu className="size-4 shrink-0 text-[var(--accent)]" aria-hidden="true" />
          <div className="min-w-0">
            <span className="block truncate text-xs font-semibold text-[var(--text-primary)]">
              Mihomo 内核管理
            </span>
            <p className="truncate text-[11px] text-[var(--text-secondary)]">
              {bundledVersion ? `模块内置 ${bundledVersion} · arm64` : '代理内核版本检查与在线更新'}
            </p>
          </div>
        </div>
        <Badge variant={status.coreAvailable ? 'success' : 'warning'} dot className="shrink-0">
          {status.coreAvailable ? '已就绪' : '未就绪'}
        </Badge>
      </div>

      <div className="flex flex-wrap items-center gap-1.5 rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-2.5 py-2">
        <span className="text-[11px] text-[var(--text-secondary)]">当前内核</span>
        <Badge variant="accent" className="font-mono">
          {currentVersion}
        </Badge>
        {usingOverride ? <Badge variant="neutral">已在线更新</Badge> : null}
        {hasBackup ? <Badge variant="neutral">含回退备份</Badge> : null}
        {hasNewVersion && info?.latestVersion ? (
          <Badge variant="success">发现新版 {info.latestVersion}</Badge>
        ) : showUpToDate && checkedTimeLabel ? (
          <>
            <Badge variant="success">已是最新</Badge>
            <span className="ml-auto text-[10px] text-[var(--text-secondary)] tabular-nums">
              上次检查 {checkedTimeLabel}
            </span>
          </>
        ) : null}
      </div>

      <div className="flex flex-col gap-1.5">
        <span className="text-[11px] font-medium text-[var(--text-secondary)]">更新通道</span>
        <SegmentedControl
          options={CORE_CHANNEL_OPTIONS}
          value={channel}
          onValueChange={(next) => {
            if (!busyAny) setChannel(next);
          }}
          size="sm"
          fullWidth
          ariaLabel="Mihomo 更新通道选择"
        />
      </div>

      <SettingRow
        variant="plain"
        title="优先通过当前代理下载"
        description="开启后检查更新和拉取安装包优先走本机代理，提升下载成功率"
        control={
          <Switch
            checked={useProxy}
            disabled={busyAny}
            onCheckedChange={setUseProxy}
            aria-label="优先通过当前代理下载内核"
          />
        }
      />

      <div className="rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)]">
        <button
          type="button"
          aria-expanded={mirrorOpen}
          aria-label={mirrorOpen ? '收起镜像加速设置' : '展开镜像加速设置'}
          onClick={() => setMirrorOpen((prev) => !prev)}
          className="flex w-full cursor-pointer items-center justify-between gap-2 px-2.5 py-2 text-left text-[11px] font-medium text-[var(--text-primary)]"
        >
          <span>GitHub 镜像加速（可选）</span>
          {mirrorOpen ? (
            <ChevronUp className="size-3.5 text-[var(--text-secondary)]" />
          ) : (
            <ChevronDown className="size-3.5 text-[var(--text-secondary)]" />
          )}
        </button>
        {mirrorOpen ? (
          <div className="flex flex-col gap-1.5 border-t border-[var(--border-hairline)] px-2.5 py-2">
            <Input
              mono
              value={mirrorPrefix}
              disabled={busyAny}
              placeholder="例如 https://gh-proxy.com/"
              aria-label="GitHub 镜像加速前缀"
              onChange={(e) => setMirrorPrefix(e.target.value)}
            />
            <p className="text-[10px] leading-relaxed text-[var(--text-secondary)]">
              直连 GitHub 较慢时可填写自定义加速前缀，留空则直接连接官方发布源。
            </p>
          </div>
        ) : null}
      </div>

      {active && updateStatus ? (
        <div className="flex flex-col gap-1.5 rounded-[var(--radius-control)] border border-[color-mix(in_oklab,var(--accent)_35%,transparent)] bg-[var(--accent-soft)] p-2.5">
          <ProgressBar
            size="sm"
            tone="accent"
            value={phase === 'downloading' ? progressPercent : phase === 'checking' ? 15 : 95}
            label={formatCoreUpdatePhaseLabel(
              phase,
              updateStatus.downloadedBytes,
              updateStatus.totalBytes,
            )}
            showValue={phase === 'downloading' && Boolean(updateStatus.totalBytes)}
          />
        </div>
      ) : null}

      {phase === 'succeeded' && updateStatus?.message ? (
        <StatusBanner tone="success" title="内核更新成功" description={updateStatus.message} />
      ) : null}

      {phase === 'failed' ? (
        <StatusBanner
          tone="danger"
          title={updateStatus?.rolledBack ? '更新失败，已自动回滚原版本' : '内核更新失败'}
          description={updateStatus?.message || '下载或校验未通过，请稍后重试或检查网络。'}
        />
      ) : null}

      {hasNewVersion && info ? (
        <CoreUpdateReleaseBox
          currentVersion={currentVersion}
          info={info}
          busy={busyAny}
          updating={starting || active}
          onDownloadAndApply={handleDownloadAndApply}
        />
      ) : null}

      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="md"
          variant={hasNewVersion ? 'secondary' : 'primary'}
          className="min-w-[120px] flex-1"
          disabled={busyAny}
          aria-label="检查 Mihomo 内核更新"
          onClick={handleCheck}
        >
          <RefreshCw className={cn('size-3.5', checking && 'animate-spin')} />
          <span>{checking ? '正在检查...' : '检查更新'}</span>
        </Button>

        {hasBackup ? (
          <Button
            size="md"
            variant="secondary"
            disabled={busyAny}
            aria-label="回退至上一版本 Mihomo 内核"
            onClick={() => void onRollback()}
          >
            <History className="size-3.5" />
            <span>{rollingBack ? '回退中...' : '回退上一版本'}</span>
          </Button>
        ) : null}

        {usingOverride ? (
          <Button
            size="md"
            variant="secondary"
            disabled={busyAny}
            aria-label="恢复模块内置 Mihomo 内核"
            onClick={() => void onRestoreBundled()}
          >
            <RotateCcw className="size-3.5" />
            <span>{restoring ? '恢复中...' : '恢复内置内核'}</span>
          </Button>
        ) : null}
      </div>
    </Card>
  );
}
