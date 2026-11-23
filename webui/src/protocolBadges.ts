/**
 * ClashMeta (Mihomo) protocol badge formatters and leaf-node classification helpers.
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

/**
 * Formats a Mihomo/ClashMeta protocol or strategy group type name into a compact UI badge label.
 */
export function formatProtocolBadge(protocol: string): string {
  const trimmed = protocol.trim();
  if (!trimmed) return '未知';
  const key = trimmed.toLowerCase().replace(/[\s_-]+/g, '');
  return PROTOCOL_BADGE_MAP[key] ?? trimmed;
}

/**
 * Returns `true` when `protocol` represents a real dialable outbound proxy node rather than
 * a strategy group or built-in rule action (`DIRECT`, `REJECT`, `PASS`, `Relay`, etc.).
 */
export function isLeafProxyProtocol(protocol: string): boolean {
  const key = protocol
    .trim()
    .toLowerCase()
    .replace(/[\s_-]+/g, '');
  return key.length > 0 && !NON_LEAF_PROTOCOLS.has(key);
}
