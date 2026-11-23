/**
 * Persistent UI preferences for the Nodes tab: remembered selected strategy group per
 * subscription and delay-sorting toggle, stored resiliently in `localStorage`.
 */

import type { ProxyGroupView } from './types.ts';

/** Storage key for persisted SideVeil Proxy Nodes tab preferences. */
export const GROUP_PREFS_STORAGE_KEY = 'sideveil.proxy.groupPrefs.v1';

const DEFAULT_SUB_KEY = '__default__';

/** Minimal storage interface allowing deterministic unit testing without a DOM. */
export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

/** Persisted strategy-group card preferences. */
export interface ProxyGroupPrefs {
  selectedGroupBySub: Record<string, string>;
  sortByDelay: boolean;
}

function defaultPrefs(): ProxyGroupPrefs {
  return { selectedGroupBySub: {}, sortByDelay: false };
}

function resolveStorage(storage?: StorageLike | null): StorageLike | null {
  if (storage !== undefined) return storage;
  try {
    return typeof localStorage !== 'undefined' ? localStorage : null;
  } catch {
    return null;
  }
}

/** Loads persisted group preferences, falling back safely on missing or malformed storage data. */
export function loadGroupPrefs(storage?: StorageLike | null): ProxyGroupPrefs {
  const store = resolveStorage(storage);
  if (!store) return defaultPrefs();
  try {
    const raw = store.getItem(GROUP_PREFS_STORAGE_KEY);
    if (!raw) return defaultPrefs();
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return defaultPrefs();
    }
    const obj = parsed as Record<string, unknown>;
    const rawMap = obj.selectedGroupBySub;
    const selectedGroupBySub: Record<string, string> = {};
    if (rawMap && typeof rawMap === 'object' && !Array.isArray(rawMap)) {
      for (const [key, val] of Object.entries(rawMap as Record<string, unknown>)) {
        if (typeof val === 'string' && val.trim().length > 0) {
          selectedGroupBySub[key] = val;
        }
      }
    }
    return {
      selectedGroupBySub,
      sortByDelay: typeof obj.sortByDelay === 'boolean' ? obj.sortByDelay : false,
    };
  } catch {
    return defaultPrefs();
  }
}

/** Persists group preferences best-effort without throwing in restricted WebViews or SSR. */
export function saveGroupPrefs(prefs: ProxyGroupPrefs, storage?: StorageLike | null): void {
  const store = resolveStorage(storage);
  if (!store) return;
  try {
    store.setItem(GROUP_PREFS_STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // Ignore quota or privacy-mode storage failures.
  }
}

/** Returns a new preferences snapshot recording `groupName` for `subscriptionId`. */
export function rememberSelectedGroup(
  prefs: ProxyGroupPrefs,
  subscriptionId: string | null | undefined,
  groupName: string,
): ProxyGroupPrefs {
  const key = subscriptionId && subscriptionId.length > 0 ? subscriptionId : DEFAULT_SUB_KEY;
  if (prefs.selectedGroupBySub[key] === groupName) return prefs;
  return {
    ...prefs,
    selectedGroupBySub: {
      ...prefs.selectedGroupBySub,
      [key]: groupName,
    },
  };
}

/**
 * Resolves the active group name for `groups`, preferring the remembered group for
 * `subscriptionId` (then `currentSelection`) and falling back cleanly to `groups[0].name`.
 */
export function resolveSelectedGroup(
  groups: readonly ProxyGroupView[],
  currentSelection: string | null,
  prefs: ProxyGroupPrefs,
  subscriptionId: string | null | undefined,
): string | null {
  if (groups.length === 0) return null;
  const key = subscriptionId && subscriptionId.length > 0 ? subscriptionId : DEFAULT_SUB_KEY;
  const remembered = prefs.selectedGroupBySub[key];
  if (remembered && groups.some((g) => g.name === remembered)) {
    return remembered;
  }
  if (currentSelection && groups.some((g) => g.name === currentSelection)) {
    return currentSelection;
  }
  return groups[0]?.name ?? null;
}
