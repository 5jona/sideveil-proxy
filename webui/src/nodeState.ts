/**
 * Pure immutable state transitions and delay sorting helpers for strategy groups and proxy nodes.
 */

import { formatProtocolBadge, isLeafProxyProtocol } from './protocolBadges.ts';
import type { ProxyGroupView, ProxyNodeView } from './types.ts';

export { formatProxyError } from './errors.ts';
export { formatProtocolBadge, isLeafProxyProtocol } from './protocolBadges.ts';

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

/**
 * Immutably merges a group latency test result map into all matching nodes across groups.
 * When `testedGroupName` is provided, leaf nodes inside that group omitted by Mihomo's
 * `/group/{name}/delay` response are marked timed out (`delayMs: undefined, alive: false`).
 */
export function patchGroupDelays(
  groups: ProxyGroupView[],
  delays: Record<string, number | null>,
  testedGroupName?: string,
): ProxyGroupView[] {
  const timedOutLeafNames = new Set<string>();
  if (testedGroupName) {
    const testedGroup = groups.find((g) => g.name === testedGroupName);
    if (testedGroup) {
      for (const node of testedGroup.nodes) {
        if (!Object.hasOwn(delays, node.name) && isLeafProxyProtocol(node.protocol)) {
          timedOutLeafNames.add(node.name);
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
      if (timedOutLeafNames.has(node.name) && (node.delayMs != null || node.alive)) {
        nodesChanged = true;
        return { name: node.name, protocol: node.protocol, alive: false };
      }
      return node;
    });
    if (!nodesChanged) return group;
    groupsChanged = true;
    return { ...group, nodes: nextNodes };
  });
  return groupsChanged ? nextGroups : groups;
}

function sortableDelayValue(node: ProxyNodeView): number {
  if (!node.alive || node.delayMs == null || !Number.isFinite(node.delayMs) || node.delayMs <= 0) {
    return Number.POSITIVE_INFINITY;
  }
  return node.delayMs;
}

/**
 * Returns `true` when a live node has timed out or is marked unreachable.
 */
export function isNodeUnavailable(node: ProxyNodeView): boolean {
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
