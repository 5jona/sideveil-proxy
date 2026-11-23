/**
 * Shared TypeScript domain models, JSON-RPC 2.0 contracts, and pure UI formatting helpers.
 * All wire types, constants, RPC maps, and event maps are generated from `contracts/proxy.contract.json`.
 */

import { PROXY_METHODS } from './generated/proxyContract.ts';

export * from './generated/proxyContract.ts';

/** Alias of generated {@link PROXY_METHODS} preserved for existing callers. */
export const RPC_METHODS = PROXY_METHODS;

export type DelayBadgeTone = 'success' | 'warning' | 'danger' | 'neutral';

const BYTE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB'] as const;

/**
 * Format a byte count into a human-readable string (e.g., `12.5 GB`).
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
 * Format an optional Unix epoch timestamp (in seconds) as `YYYY-MM-DD`, or `长期有效` when absent.
 */
export function formatExpireDate(epochSecs?: number | null): string {
  if (epochSecs == null || !Number.isFinite(epochSecs) || epochSecs <= 0) {
    return '长期有效';
  }
  return new Date(epochSecs * 1000).toISOString().slice(0, 10);
}

/**
 * Map a node latency measurement in milliseconds to a semantic badge tone.
 * - `< 150ms` -> `success`
 * - `< 350ms` -> `warning`
 * - `>= 350ms` or `<= 0` -> `danger`
 * - `null` / `undefined` (untested) -> `neutral`
 */
export function delayTone(delayMs?: number | null): DelayBadgeTone {
  if (delayMs == null || !Number.isFinite(delayMs)) {
    return 'neutral';
  }
  if (delayMs <= 0 || delayMs >= 350) {
    return 'danger';
  }
  if (delayMs < 150) {
    return 'success';
  }
  return 'warning';
}
