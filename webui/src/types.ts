/**
 * Shared TypeScript domain models, JSON-RPC 2.0 contracts, and UI view helper types.
 * Wire DTOs, constants, RPC maps, and event maps are generated from `contracts/proxy.contract.json`.
 */

import { PROXY_METHODS } from './generated/proxyContract.ts';

export {
  delayTone,
  formatBytes,
  formatExpireCountdown,
  formatExpireDate,
  formatSpeed,
  formatUpdatedRelative,
} from './formatters.ts';
export * from './generated/proxyContract.ts';
export * from './generated/proxyModels.ts';
export * from './generated/proxySettings.ts';

/** Alias of generated {@link PROXY_METHODS} preserved for existing callers. */
export const RPC_METHODS = PROXY_METHODS;

/** Semantic badge tone used to render proxy node latency readouts. */
export type DelayBadgeTone = 'success' | 'warning' | 'danger' | 'neutral';

/** Top-level navigation tab identifier inside the SideVeil Proxy drawer. */
export type ProxyTabId = 'nodes' | 'activity' | 'subscriptions' | 'settings';

/**
 * Runtime type guard verifying whether an arbitrary tab key is a valid {@link ProxyTabId}.
 */
export function isProxyTabId(value: string): value is ProxyTabId {
  return (
    value === 'nodes' || value === 'activity' || value === 'subscriptions' || value === 'settings'
  );
}
