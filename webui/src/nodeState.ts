/**
 * Pure immutable state transitions, multi-level strategy chain resolution, and delay sorting
 * helpers for ClashMeta (Mihomo) strategy groups and proxy nodes.
 */

import {
  formatProtocolBadge,
  isBuiltinActionProtocol,
  isLeafProxyProtocol,
  isStrategyGroupProtocol,
} from './protocolBadges.ts';
import type { ProxyGroupView, ProxyNodeView } from './types.ts';

export { formatProxyError } from './errors.ts';
export {
  formatProtocolBadge,
  isBuiltinActionProtocol,
  isLeafProxyProtocol,
  isStrategyGroupProtocol,
} from './protocolBadges.ts';

const MAX_CHAIN_DEPTH = 8;

/**
 * Immutably updates the selected node of a single proxy group while preserving object references
 * for all unaffected groups and node rows.
 */
export function patchSelectedNode(
  groups: ProxyGroupView[],
  groupName: string,
  nodeName: string,
): ProxyGroupView[] {
  let changed = false;
  const next = groups.map((group) => {
    if (group.name !== groupName || group.selected === nodeName) {
      return group;
    }
    changed = true;
    return { ...group, selected: nodeName };
  });
  return changed ? next : groups;
}

/**
 * Immutably updates the delay and liveness of a single node across all groups that reference it.
 */
export function patchNodeDelay(
  groups: ProxyGroupView[],
  nodeName: string,
  delayMs: number | null | undefined,
  alive: boolean,
): ProxyGroupView[] {
  const normalizedDelay = delayMs ?? undefined;
  let groupsChanged = false;
  const nextGroups = groups.map((group) => {
    let nodesChanged = false;
    const nextNodes = group.nodes.map((node) => {
      if (node.name !== nodeName || (node.delayMs === normalizedDelay && node.alive === alive)) {
        return node;
      }
      nodesChanged = true;
      return normalizedDelay === undefined
        ? { name: node.name, protocol: node.protocol, alive }
        : { ...node, delayMs: normalizedDelay, alive };
    });
    if (!nodesChanged) return group;
    groupsChanged = true;
    return { ...group, nodes: nextNodes };
  });
  return groupsChanged ? nextGroups : groups;
}

function syncSubgroupNodeStates(
  groups: ProxyGroupView[],
  testedGroupName?: string,
): ProxyGroupView[] {
  if (!testedGroupName) return groups;
  const groupByName = new Map(groups.map((g) => [g.name, g]));

  const resolveGroupHealth = (
    name: string,
    visited = new Set<string>(),
  ): { delayMs: number | undefined; alive: boolean } | null => {
    if (visited.has(name) || visited.size >= MAX_CHAIN_DEPTH) return null;
    const targetGroup = groupByName.get(name);
    if (!targetGroup) return null;
    visited.add(name);

    const selectedEntry = targetGroup.nodes.find((n) => n.name === targetGroup.selected);
    if (selectedEntry && groupByName.has(selectedEntry.name)) {
      return resolveGroupHealth(selectedEntry.name, visited);
    }
    if (selectedEntry && isLeafProxyProtocol(selectedEntry.protocol)) {
      return { delayMs: selectedEntry.delayMs, alive: selectedEntry.alive };
    }
    const anyAliveLeaf = targetGroup.nodes.find(
      (n) => isLeafProxyProtocol(n.protocol) && n.alive && n.delayMs != null && n.delayMs > 0,
    );
    if (anyAliveLeaf) {
      return { delayMs: anyAliveLeaf.delayMs, alive: true };
    }
    const hasLeaf = targetGroup.nodes.some((n) => isLeafProxyProtocol(n.protocol));
    return hasLeaf ? { delayMs: undefined, alive: false } : null;
  };

  let changed = false;
  const synced = groups.map((group) => {
    let rowChanged = false;
    const nextNodes = group.nodes.map((node) => {
      if (!isStrategyGroupProtocol(node.protocol)) return node;
      const health = resolveGroupHealth(node.name);
      if (!health) return node;
      if (node.delayMs === health.delayMs && node.alive === health.alive) {
        return node;
      }
      rowChanged = true;
      return health.delayMs === undefined
        ? { name: node.name, protocol: node.protocol, alive: health.alive }
        : { ...node, delayMs: health.delayMs, alive: health.alive };
    });
    if (!rowChanged) return group;
    changed = true;
    return { ...group, nodes: nextNodes };
  });
  return changed ? synced : groups;
}

/**
 * Immutably merges a group latency test result map into all matching nodes across groups.
 * When `testedGroupName` is provided, leaf nodes omitted by Mihomo's `/group/{name}/delay`
 * response (including full-group `{}` timeout) are marked timed out and nested sub-group
 * delay badges are synchronized with their child nodes.
 */
export function patchGroupDelays(
  groups: ProxyGroupView[],
  delays: Record<string, number | null>,
  testedGroupName?: string,
): ProxyGroupView[] {
  const timedOutNames = new Set<string>();
  const allEmpty = Object.keys(delays).length === 0;
  if (testedGroupName) {
    const testedGroup = groups.find((g) => g.name === testedGroupName);
    if (testedGroup) {
      for (const node of testedGroup.nodes) {
        if (!Object.hasOwn(delays, node.name)) {
          if (
            isLeafProxyProtocol(node.protocol) ||
            (allEmpty && isStrategyGroupProtocol(node.protocol))
          ) {
            timedOutNames.add(node.name);
          }
        }
      }
    }
  }

  let groupsChanged = false;
  const nextGroups = groups.map((group) => {
    let nodesChanged = false;
    const nextNodes = group.nodes.map((node) => {
      if (Object.hasOwn(delays, node.name)) {
        const rawDelay = delays[node.name];
        const validDelay =
          typeof rawDelay === 'number' && Number.isFinite(rawDelay) && rawDelay > 0
            ? rawDelay
            : undefined;
        const alive = validDelay !== undefined;
        if (node.delayMs === validDelay && node.alive === alive) {
          return node;
        }
        nodesChanged = true;
        return validDelay === undefined
          ? { name: node.name, protocol: node.protocol, alive }
          : { ...node, delayMs: validDelay, alive };
      }
      if (timedOutNames.has(node.name) && (node.delayMs != null || node.alive)) {
        nodesChanged = true;
        return { name: node.name, protocol: node.protocol, alive: false };
      }
      return node;
    });
    if (!nodesChanged) return group;
    groupsChanged = true;
    return { ...group, nodes: nextNodes };
  });

  const base = groupsChanged ? nextGroups : groups;
  return syncSubgroupNodeStates(base, testedGroupName);
}

/**
 * Resolves the multi-level selection chain starting at `groupName` (with cycle protection),
 * e.g. `['自动选择', '香港 BGP-02']` when `节点选择` points to `自动选择`.
 */
export function resolveEffectiveChain(
  groups: readonly ProxyGroupView[],
  groupName: string,
): string[] {
  const byName = new Map(groups.map((g) => [g.name, g]));
  const startGroup = byName.get(groupName);
  if (!startGroup?.selected) return [];

  const chain: string[] = [];
  const visited = new Set<string>([groupName]);
  let current = startGroup.selected;

  while (current && chain.length < MAX_CHAIN_DEPTH) {
    chain.push(current);
    if (visited.has(current)) break;
    visited.add(current);
    const nextGroup = byName.get(current);
    if (!nextGroup?.selected) break;
    current = nextGroup.selected;
  }
  return chain;
}

function sortableDelayValue(node: ProxyNodeView): number {
  if (isBuiltinActionProtocol(node.protocol)) {
    return Number.POSITIVE_INFINITY - 1;
  }
  if (!node.alive || node.delayMs == null || !Number.isFinite(node.delayMs) || node.delayMs <= 0) {
    return Number.POSITIVE_INFINITY;
  }
  return node.delayMs;
}

/**
 * Returns `true` when a live node has timed out or is marked unreachable.
 * Built-in rule actions (`DIRECT`, `REJECT`, `PASS`) are never treated as timed-out servers.
 */
export function isNodeUnavailable(node: ProxyNodeView): boolean {
  if (isBuiltinActionProtocol(node.protocol)) {
    return false;
  }
  return !node.alive || (node.delayMs != null && node.delayMs <= 0);
}

/**
 * Filters nodes by search query (matching name, raw protocol, or formatted badge) and optionally
 * hides timed-out/unavailable nodes while live telemetry is active.
 */
export function filterNodes(
  nodes: readonly ProxyNodeView[],
  searchQuery: string,
  hideUnavailable: boolean,
  isLive: boolean,
): readonly ProxyNodeView[] {
  const needle = searchQuery.trim().toLowerCase();
  const shouldFilterUnavailable = isLive && hideUnavailable;
  if (!needle && !shouldFilterUnavailable) {
    return nodes;
  }
  return nodes.filter((node) => {
    if (shouldFilterUnavailable && isNodeUnavailable(node)) {
      return false;
    }
    if (!needle) return true;
    const badge = formatProtocolBadge(node.protocol).toLowerCase();
    return (
      node.name.toLowerCase().includes(needle) ||
      node.protocol.toLowerCase().includes(needle) ||
      badge.includes(needle)
    );
  });
}

/**
 * Returns nodes in original declaration order or stably sorted ascending by valid latency
 * (with untested and timed-out nodes placed at the bottom).
 */
export function sortNodesByDelay(
  nodes: readonly ProxyNodeView[],
  sortByDelay: boolean,
): readonly ProxyNodeView[] {
  if (!sortByDelay || nodes.length <= 1) {
    return nodes;
  }
  return [...nodes].sort((a, b) => sortableDelayValue(a) - sortableDelayValue(b));
}
