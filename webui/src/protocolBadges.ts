/**
 * ClashMeta (Mihomo) protocol badge formatters and node-kind classification helpers.
 */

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
  relay: '链式',
  direct: '直连',
  reject: '拒绝',
  rejectdrop: '拒绝',
  pass: '放行',
  snell: 'Snell',
  socks5: 'SOCKS5',
  http: 'HTTP',
  ssh: 'SSH',
};

const STRATEGY_GROUP_PROTOCOLS = new Set([
  'selector',
  'select',
  'urltest',
  'fallback',
  'loadbalance',
  'relay',
]);

const BUILTIN_ACTION_PROTOCOLS = new Set(['direct', 'reject', 'rejectdrop', 'pass']);

function normalizeProtocolKey(protocol: string): string {
  return protocol
    .trim()
    .toLowerCase()
    .replace(/[\s_-]+/g, '');
}

/**
 * Formats a Mihomo/ClashMeta protocol or strategy group type name into a compact UI badge label.
 */
export function formatProtocolBadge(protocol: string): string {
  const trimmed = protocol.trim();
  if (!trimmed) return '未知';
  const key = normalizeProtocolKey(trimmed);
  return PROTOCOL_BADGE_MAP[key] ?? trimmed;
}

/**
 * Returns `true` when `protocol` is a built-in rule action (`DIRECT`, `REJECT`, `REJECT-DROP`, `PASS`)
 * that does not represent a testable proxy server.
 */
export function isBuiltinActionProtocol(protocol: string): boolean {
  return BUILTIN_ACTION_PROTOCOLS.has(normalizeProtocolKey(protocol));
}

/**
 * Returns `true` when `protocol` represents a nested strategy group (`Selector`, `URLTest`, `Fallback`, etc.).
 */
export function isStrategyGroupProtocol(protocol: string): boolean {
  return STRATEGY_GROUP_PROTOCOLS.has(normalizeProtocolKey(protocol));
}

/**
 * Returns `true` when `protocol` represents a real dialable outbound proxy node rather than
 * a strategy group or built-in rule action (`DIRECT`, `REJECT`, `PASS`, `Relay`, etc.).
 */
export function isLeafProxyProtocol(protocol: string): boolean {
  const key = normalizeProtocolKey(protocol);
  return key.length > 0 && !STRATEGY_GROUP_PROTOCOLS.has(key) && !BUILTIN_ACTION_PROTOCOLS.has(key);
}
