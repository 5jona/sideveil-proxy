/**
 * Stateful Mihomo core updater mock supporting checkUpdate, simulated progress progression,
 * rollback, and restoreBundled for browser preview and schema contract tests.
 */

import type {
  CheckCoreUpdateParams,
  CoreUpdateChannel,
  CoreUpdateInfo,
  CoreUpdatePhase,
  CoreUpdateStatusResponse,
  ProxyStatusResponse,
  StartCoreUpdateParams,
} from './types.ts';

const BUNDLED_VERSION = 'v1.19.34';
const STABLE_LATEST_VERSION = 'v1.19.35';
const ALPHA_LATEST_VERSION = 'alpha-20260120';
const MOCK_ASSET_SIZE = 10_485_760;

export interface MockCoreUpdateController {
  checkUpdate: (params?: CheckCoreUpdateParams) => CoreUpdateInfo;
  startUpdate: (params?: StartCoreUpdateParams) => CoreUpdateStatusResponse;
  getUpdateStatus: () => CoreUpdateStatusResponse;
  rollback: () => CoreUpdateStatusResponse;
  restoreBundled: () => CoreUpdateStatusResponse;
}

function cloneInfo(info: CoreUpdateInfo): CoreUpdateInfo {
  return {
    usingOverride: info.usingOverride,
    hasBackup: info.hasBackup,
    channel: info.channel,
    updateAvailable: info.updateAvailable,
    ...(info.currentVersion !== undefined ? { currentVersion: info.currentVersion } : {}),
    ...(info.bundledVersion !== undefined ? { bundledVersion: info.bundledVersion } : {}),
    ...(info.latestVersion !== undefined ? { latestVersion: info.latestVersion } : {}),
    ...(info.publishedAt !== undefined ? { publishedAt: info.publishedAt } : {}),
    ...(info.releaseNotes !== undefined ? { releaseNotes: info.releaseNotes } : {}),
    ...(info.assetName !== undefined ? { assetName: info.assetName } : {}),
    ...(info.assetSize !== undefined ? { assetSize: info.assetSize } : {}),
    ...(info.downloadUrl !== undefined ? { downloadUrl: info.downloadUrl } : {}),
    ...(info.sha256 !== undefined ? { sha256: info.sha256 } : {}),
    ...(info.checkedAtMs !== undefined ? { checkedAtMs: info.checkedAtMs } : {}),
  };
}

export function createMockCoreUpdateController(
  status: ProxyStatusResponse,
): MockCoreUpdateController {
  let channel: CoreUpdateChannel = 'stable';
  let currentVersion = status.coreVersion ?? BUNDLED_VERSION;
  let backupVersion: string | null = null;
  let phase: CoreUpdatePhase = 'idle';
  let targetVersion: string | undefined;
  let downloadedBytes = 0;
  let totalBytes: number | undefined;
  let message: string | undefined;
  let rolledBack = false;
  let progressStep = 0;

  let info: CoreUpdateInfo = {
    currentVersion,
    bundledVersion: BUNDLED_VERSION,
    usingOverride: false,
    hasBackup: false,
    channel,
    updateAvailable: false,
  };

  const syncInfoVersions = (nextChannel: CoreUpdateChannel) => {
    channel = nextChannel;
    info.channel = nextChannel;
    info.currentVersion = currentVersion;
    info.bundledVersion = BUNDLED_VERSION;
    info.usingOverride = currentVersion !== BUNDLED_VERSION;
    info.hasBackup = backupVersion !== null;
    status.coreVersion = currentVersion;
  };

  const buildStatus = (): CoreUpdateStatusResponse => ({
    phase,
    channel,
    downloadedBytes,
    rolledBack,
    info: cloneInfo(info),
    ...(targetVersion !== undefined ? { targetVersion } : {}),
    ...(totalBytes !== undefined ? { totalBytes } : {}),
    ...(message !== undefined ? { message } : {}),
  });

  const checkUpdate = (params?: CheckCoreUpdateParams): CoreUpdateInfo => {
    const nextChannel: CoreUpdateChannel = params?.channel === 'alpha' ? 'alpha' : 'stable';
    const latest = nextChannel === 'alpha' ? ALPHA_LATEST_VERSION : STABLE_LATEST_VERSION;
    const assetName = `mihomo-android-arm64-v8-${latest}.gz`;
    syncInfoVersions(nextChannel);
    info = {
      ...info,
      channel: nextChannel,
      latestVersion: latest,
      publishedAt: '2026-01-15T08:00:00Z',
      releaseNotes:
        nextChannel === 'alpha'
          ? '测试版预览：优化 TUN UDP 吞吐与 DNS 缓存命中率。'
          : '正式版更新：修复 Android 16 TUN UDP 稳定性并降低内存占用。',
      assetName,
      assetSize: MOCK_ASSET_SIZE,
      downloadUrl: `https://releases.example.invalid/MetaCubeX/mihomo/releases/download/${latest}/${assetName}`,
      sha256: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      updateAvailable: currentVersion !== latest,
      checkedAtMs: Date.now(),
    };
    return cloneInfo(info);
  };

  const startUpdate = (params?: StartCoreUpdateParams): CoreUpdateStatusResponse => {
    const nextChannel: CoreUpdateChannel = params?.channel === 'alpha' ? 'alpha' : channel;
    const checked = checkUpdate({ channel: nextChannel });
    targetVersion = params?.targetVersion?.trim() || checked.latestVersion || STABLE_LATEST_VERSION;
    phase = 'downloading';
    progressStep = 1;
    downloadedBytes = Math.round(MOCK_ASSET_SIZE * 0.25);
    totalBytes = MOCK_ASSET_SIZE;
    rolledBack = false;
    message = `正在下载 Mihomo ${targetVersion}`;
    return buildStatus();
  };

  const getUpdateStatus = (): CoreUpdateStatusResponse => {
    if (phase === 'downloading') {
      progressStep += 1;
      if (progressStep === 2) {
        downloadedBytes = Math.round(MOCK_ASSET_SIZE * 0.68);
        message = `正在下载 Mihomo ${targetVersion ?? ''}`.trim();
      } else {
        downloadedBytes = MOCK_ASSET_SIZE;
        phase = 'verifying';
        message = '正在校验 SHA256 完整性';
      }
    } else if (phase === 'verifying') {
      phase = 'applying';
      message = '正在平滑切换内核并重启代理';
    } else if (phase === 'applying') {
      backupVersion = currentVersion;
      currentVersion = targetVersion ?? STABLE_LATEST_VERSION;
      syncInfoVersions(channel);
      info.updateAvailable = false;
      info.checkedAtMs = Date.now();
      phase = 'succeeded';
      message = `已更新 Mihomo 内核至 ${currentVersion}`;
    }
    return buildStatus();
  };

  const rollback = (): CoreUpdateStatusResponse => {
    if (!backupVersion) {
      throw new Error('no backup core available for rollback');
    }
    const prev = backupVersion;
    backupVersion = null;
    currentVersion = prev;
    syncInfoVersions(channel);
    info.updateAvailable = info.latestVersion != null && info.latestVersion !== currentVersion;
    phase = 'idle';
    targetVersion = undefined;
    downloadedBytes = 0;
    totalBytes = undefined;
    rolledBack = true;
    message = `已回退至上一版本 ${currentVersion}`;
    return buildStatus();
  };

  const restoreBundled = (): CoreUpdateStatusResponse => {
    backupVersion = currentVersion !== BUNDLED_VERSION ? currentVersion : null;
    currentVersion = BUNDLED_VERSION;
    syncInfoVersions(channel);
    info.updateAvailable = info.latestVersion != null && info.latestVersion !== currentVersion;
    phase = 'idle';
    targetVersion = undefined;
    downloadedBytes = 0;
    totalBytes = undefined;
    rolledBack = false;
    message = `已恢复内置内核 ${BUNDLED_VERSION}`;
    return buildStatus();
  };

  return { checkUpdate, startUpdate, getUpdateStatus, rollback, restoreBundled };
}
