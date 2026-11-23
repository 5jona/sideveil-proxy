import type { ProxyGroupView, ProxyNodeView } from './types.ts';

const PROTOCOL_BADGE_MAP: Readonly<Record<string, string>> = {
  hysteria2: 'Hy2',
  hy2: 'Hy2',
  hysteria: 'Hy',
  shadowsocks: 'SS',
  ss: 'SS',
  shadowsocksr: 'SSR',
  ssr: 'SSR',
  vless: 'VLESS',
  vmess: 'VMess',
  trojan: 'Trojan',
  anytls: 'AnyTLS',
  tuic: 'TUIC',
  mieru: 'Mieru',
  wireguard: 'WG',
  wg: 'WG',
  urltest: '自动',
  selector: '策略',
  select: '策略',
  fallback: '故障转移',
  loadbalance: '均衡',
  direct: '直连',
  reject: '拒绝',
  rejectdrop: '拒绝',
  snell: 'Snell',
  socks5: 'SOCKS5',
  http: 'HTTP',
  ssh: 'SSH',
};

/**
 * Format a Mihomo/ClashMeta protocol or group type name into a compact UI badge label.
 */
export function formatProtocolBadge(protocol: string): string {
  const trimmed = protocol.trim();
  if (!trimmed) return '未知';
  const key = trimmed.toLowerCase().replace(/[\s_-]+/g, '');
  return PROTOCOL_BADGE_MAP[key] ?? trimmed;
}

/**
 * Immutably update the selected node of a single proxy group while preserving object references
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
 * Immutably update the delay and liveness of a single node across all groups that reference it.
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

const NON_LEAF_PROTOCOLS = new Set([
  'selector',
  'select',
  'urltest',
  'fallback',
  'loadbalance',
  'relay',
  'direct',
  'reject',
  'rejectdrop',
  'pass',
]);

function isLeafProxyProtocol(protocol: string): boolean {
  const key = protocol
    .trim()
    .toLowerCase()
    .replace(/[\s_-]+/g, '');
  return key.length > 0 && !NON_LEAF_PROTOCOLS.has(key);
}

/**
 * Immutably merge a group latency test result map into all matching nodes across groups.
 * When `testedGroupName` is provided, leaf nodes inside that group omitted by Mihomo's
 * `/group/{name}/delay` response are marked timed out (`delayMs: null, alive: false`).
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
 * Return nodes in original order or stably sorted ascending by valid latency (untested/timed-out
 * nodes placed at the bottom).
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

const ERROR_MESSAGE_RULES: readonly [RegExp, string][] = [
  [/timed?\s*out|timeout/i, '操作超时，请检查网络或内核状态'],
  [/no active subscription/i, '请先导入并启用订阅后再启动代理'],
  [/proxy core is not running|core is not running/i, '代理尚未启动，请先启动代理'],
  [/mihomo binary not found/i, '未找到 Mihomo 内核文件，请检查模块安装'],
  [/external controller did not become ready/i, 'Mihomo 内核启动超时，请稍后重试'],
  [/failed to spawn mihomo/i, 'Mihomo 内核启动失败'],
  [/subscription not found/i, '未找到对应的订阅配置'],
  [/subscription name is required/i, '订阅名称不能为空'],
  [/either url or rawYaml/i, '请提供订阅链接或 YAML 内容'],
];

/**
 * Convert an unknown RPC or runtime error into a concise Chinese user-facing message.
 */
export function formatProxyError(err: unknown): string {
  const raw =
    err instanceof Error ? err.message : typeof err === 'string' ? err : String(err ?? '');
  const trimmed = raw.trim();
  if (!trimmed) return '操作失败，请稍后重试';

  for (const [pattern, localized] of ERROR_MESSAGE_RULES) {
    if (pattern.test(trimmed)) {
      return localized;
    }
  }

  const concise = trimmed.length > 110 ? `${trimmed.slice(0, 107)}...` : trimmed;
  if (/[\u4e00-\u9fff]/.test(concise)) {
    return concise;
  }
  return `操作失败：${concise}`;
}
