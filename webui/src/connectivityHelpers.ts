/**
 * Pure formatting, IP privacy masking, site probe localization, and Mihomo core update
 * state helpers shared across the Test Center and Settings surfaces.
 */

import { formatBytes } from './formatters.ts';
import type {
  CoreUpdatePhase,
  DelayBadgeTone,
  EgressIpInfo,
  SiteProbeCategory,
  SiteProbeItem,
  SiteProbeStatus,
} from './types.ts';

const SITE_CATEGORY_LABELS: Readonly<Record<SiteProbeCategory, string>> = {
  domestic: '国内直连',
  global: '海外常用',
  ai: 'AI 服务',
  streaming: '流媒体',
  push: '消息推送',
};

const SITE_DISPLAY_NAMES: Readonly<Record<string, string>> = {
  cn_direct: '国内直连',
  baidu: '国内直连',
  domestic: '国内直连',
  google: 'Google',
  github: 'GitHub',
  youtube: 'YouTube',
  openai: 'ChatGPT',
  chatgpt: 'ChatGPT',
  claude: 'Claude',
  netflix: 'Netflix',
  fcm: 'FCM 推送',
};

/**
 * Masks the host portion of an IPv4 or IPv6 address for privacy-safe default display.
 */
export function maskIpAddress(ip?: string | null): string {
  const trimmed = ip?.trim() ?? '';
  if (!trimmed) return '未知';

  const ipv4Parts = trimmed.split('.');
  if (ipv4Parts.length === 4 && ipv4Parts.every((p) => /^\d{1,3}$/.test(p))) {
    return `${ipv4Parts[0]}.${ipv4Parts[1]}.*.*`;
  }

  if (trimmed.includes(':')) {
    const segs = trimmed.split(':').filter(Boolean);
    if (segs.length >= 2) {
      return `${segs[0]}:${segs[1]}:****:****`;
    }
    return '****:****';
  }

  return trimmed.length > 6 ? `${trimmed.slice(0, 4)}***` : '***';
}

/**
 * Formats an `EgressIpInfo` geolocation string concisely (e.g. `JP · Tokyo`).
 */
export function formatEgressLocation(info: EgressIpInfo): string {
  const parts: string[] = [];
  const country = info.country?.trim();
  const region = info.region?.trim();
  const city = info.city?.trim();
  if (country) parts.push(country);
  if (city && city !== country) {
    parts.push(city);
  } else if (region && region !== country) {
    parts.push(region);
  }
  return parts.length > 0 ? parts.join(' · ') : '未知地区';
}

/**
 * Maps a `SiteProbeCategory` enum to a concise Simplified Chinese label.
 */
export function localizeSiteCategory(category: SiteProbeCategory): string {
  return SITE_CATEGORY_LABELS[category] ?? category;
}

/**
 * Resolves a friendly display name for a connectivity matrix target.
 */
export function formatSiteProbeName(item: SiteProbeItem): string {
  const key = item.id.trim().toLowerCase();
  return SITE_DISPLAY_NAMES[key] ?? item.name;
}

/**
 * Maps a `SiteProbeStatus` enum to semantic badge tone and concise Chinese label.
 */
export function siteStatusSpec(status: SiteProbeStatus): {
  label: string;
  tone: 'success' | 'warning' | 'danger';
} {
  if (status === 'ok') return { label: '正常', tone: 'success' };
  if (status === 'restricted') return { label: '受限', tone: 'warning' };
  return { label: '不可达', tone: 'danger' };
}

/**
 * Translates common English site probe failure/restriction details into concise Chinese.
 */
export function localizeSiteDetail(item: SiteProbeItem): string | null {
  const raw = item.detail?.trim() ?? '';
  if (!raw) {
    if (item.status === 'failed') return '连接超时';
    if (item.status === 'restricted') return '区域受限';
    return null;
  }
  if (/[\u4e00-\u9fff]/.test(raw)) return raw;
  if (/originals?\s*only/i.test(raw)) return '仅自制剧';
  if (/redirect/i.test(raw)) return '发生重定向';
  if (/region|asn|country|geo|blocked|restricted|403/i.test(raw)) return '区域受限';
  if (/timeout|timed?\s*out/i.test(raw)) return '连接超时';
  if (/not running|stopped/i.test(raw)) return '代理未启动';
  if (/refused|unreachable|reset|eof/i.test(raw)) return '连接失败';
  if (item.httpStatus != null && item.httpStatus >= 400) return `HTTP ${item.httpStatus}`;
  return item.status === 'restricted' ? '访问受限' : item.status === 'failed' ? '不可达' : null;
}

/**
 * Returns `true` while an asynchronous Mihomo core update is actively running.
 */
export function isCoreUpdateActive(phase?: CoreUpdatePhase | null): boolean {
  return (
    phase === 'checking' || phase === 'downloading' || phase === 'verifying' || phase === 'applying'
  );
}

/**
 * Computes clamped `0..100` download progress percentage for the Mihomo core updater.
 */
export function computeCoreUpdatePercent(downloadedBytes: number, totalBytes?: number): number {
  if (!totalBytes || !Number.isFinite(totalBytes) || totalBytes <= 0) return 0;
  if (!Number.isFinite(downloadedBytes) || downloadedBytes <= 0) return 0;
  return Math.min(100, Math.max(0, Math.round((downloadedBytes / totalBytes) * 100)));
}

/**
 * Maps a full-HTTPS website probe latency in milliseconds to a semantic badge tone:
 * - `< 1000ms` -> `'success'`
 * - `1000..2499ms` -> `'warning'`
 * - `>= 2500ms` or `<= 0` -> `'danger'`
 * - `null` / `undefined` -> `'neutral'`
 */
export function siteLatencyTone(latencyMs?: number | null): DelayBadgeTone {
  if (latencyMs == null || !Number.isFinite(latencyMs)) {
    return 'neutral';
  }
  if (latencyMs <= 0 || latencyMs >= 2500) {
    return 'danger';
  }
  if (latencyMs < 1000) {
    return 'success';
  }
  return 'warning';
}

/**
 * Formats an epoch millisecond timestamp as local 24-hour `HH:MM` (e.g. `09:05`),
 * or `null` when absent/invalid.
 */
export function formatCheckedTime(epochMs?: number | null): string | null {
  if (epochMs == null || !Number.isFinite(epochMs) || epochMs <= 0) {
    return null;
  }
  const date = new Date(epochMs);
  const hours = String(date.getHours()).padStart(2, '0');
  const minutes = String(date.getMinutes()).padStart(2, '0');
  return `${hours}:${minutes}`;
}

/**
 * Formats a concise Chinese status line for the active Mihomo core update phase.
 */
export function formatCoreUpdatePhaseLabel(
  phase: CoreUpdatePhase,
  downloadedBytes: number,
  totalBytes?: number,
): string {
  if (phase === 'checking') return '正在检查最新版本...';
  if (phase === 'downloading') {
    if (totalBytes && totalBytes > 0) {
      const pct = computeCoreUpdatePercent(downloadedBytes, totalBytes);
      return `正在下载内核 ${pct}%（${formatBytes(downloadedBytes)} / ${formatBytes(totalBytes)}）`;
    }
    return `正在下载内核（已接收 ${formatBytes(downloadedBytes)}）...`;
  }
  if (phase === 'verifying') return '正在校验文件完整性 (SHA256)...';
  if (phase === 'applying') return '正在平滑重启并切换内核...';
  if (phase === 'succeeded') return '内核更新已完成';
  if (phase === 'failed') return '内核更新未完成';
  return '内核状态正常';
}
