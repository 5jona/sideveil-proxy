/**
 * Pure formatting and semantic tone helpers for byte quotas, live throughput,
 * expiration countdowns, relative update timestamps, and node latency.
 */

import type { DelayBadgeTone } from './types.ts';

const BYTE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB'] as const;
const SECONDS_PER_DAY = 86_400;
const MS_PER_MINUTE = 60_000;
const MS_PER_HOUR = 3_600_000;
const MS_PER_DAY = 86_400_000;

/**
 * Formats a byte count into a human-readable string (e.g. `15.5 MB` or `128 GB`).
 */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return '0 B';
  }
  let value = bytes;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < BYTE_UNITS.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }
  if (unitIndex === 0) {
    return `${Math.round(value)} B`;
  }
  const formatted = value >= 100 ? value.toFixed(0) : value.toFixed(1);
  return `${formatted} ${BYTE_UNITS[unitIndex]}`;
}

/**
 * Formats a throughput rate in bytes per second (e.g. `12.4 KB/s` or `1.2 MB/s`).
 */
export function formatSpeed(bps: number): string {
  return `${formatBytes(bps)}/s`;
}

/**
 * Formats an optional Unix epoch timestamp (in seconds) as `YYYY-MM-DD`, or `长期有效` when absent.
 */
export function formatExpireDate(epochSecs?: number | null): string {
  if (epochSecs == null || !Number.isFinite(epochSecs) || epochSecs <= 0) {
    return '长期有效';
  }
  return new Date(epochSecs * 1000).toISOString().slice(0, 10);
}

/**
 * Computes a concise Chinese expiration countdown label (e.g. `剩余 12 天`, `不足 1 天`, `已到期`),
 * returning `null` when the subscription has no expiration timestamp.
 */
export function formatExpireCountdown(
  epochSecs?: number | null,
  nowMs: number = Date.now(),
): string | null {
  if (epochSecs == null || !Number.isFinite(epochSecs) || epochSecs <= 0) {
    return null;
  }
  const diffSecs = epochSecs - Math.floor(nowMs / 1000);
  if (diffSecs <= 0) {
    return '已到期';
  }
  const days = Math.floor(diffSecs / SECONDS_PER_DAY);
  if (days < 1) {
    return '不足 1 天';
  }
  return `剩余 ${days} 天`;
}

/**
 * Formats a subscription `updatedAtMs` epoch timestamp into a concise Chinese relative label.
 */
export function formatUpdatedRelative(
  updatedAtMs?: number | null,
  nowMs: number = Date.now(),
): string {
  if (updatedAtMs == null || !Number.isFinite(updatedAtMs) || updatedAtMs <= 0) {
    return '尚未同步';
  }
  const diffMs = Math.max(0, nowMs - updatedAtMs);
  if (diffMs < MS_PER_MINUTE) {
    return '刚刚更新';
  }
  if (diffMs < MS_PER_HOUR) {
    return `${Math.floor(diffMs / MS_PER_MINUTE)} 分钟前更新`;
  }
  if (diffMs < MS_PER_DAY) {
    return `${Math.floor(diffMs / MS_PER_HOUR)} 小时前更新`;
  }
  const days = Math.floor(diffMs / MS_PER_DAY);
  if (days <= 30) {
    return `${days} 天前更新`;
  }
  return `${new Date(updatedAtMs).toISOString().slice(0, 10)} 更新`;
}

/**
 * Maps a node latency measurement (`unified-delay`, 2-RTT HTTP 204) in milliseconds to a semantic tone:
 * - `< 250ms` -> `'success'`
 * - `250..599ms` -> `'warning'`
 * - `>= 600ms` or `<= 0` -> `'danger'`
 * - `null` / `undefined` (untested) -> `'neutral'`
 */
export function delayTone(delayMs?: number | null): DelayBadgeTone {
  if (delayMs == null || !Number.isFinite(delayMs)) {
    return 'neutral';
  }
  if (delayMs <= 0 || delayMs >= 600) {
    return 'danger';
  }
  if (delayMs < 250) {
    return 'success';
  }
  return 'warning';
}
