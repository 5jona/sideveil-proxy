/**
 * Static UI option descriptors shared by Settings cards.
 */

import type { FilterChipOption, SegmentedControlOption } from '@gojona/ui';
import type {
  AppRoutingMode,
  CoreLogLevel,
  CoreUpdateChannel,
  DnsEnhancedMode,
  QuicMode,
  TunStack,
} from '../types.ts';

export const TUN_STACK_OPTIONS: readonly SegmentedControlOption<TunStack>[] = [
  { value: 'mixed', label: 'Mixed' },
  { value: 'gvisor', label: 'gVisor' },
  { value: 'system', label: 'System' },
];

export const DNS_MODE_OPTIONS: readonly SegmentedControlOption<DnsEnhancedMode>[] = [
  { value: 'fake-ip', label: 'Fake-IP' },
  { value: 'redir-host', label: 'Redir-Host' },
];

export const QUIC_MODE_OPTIONS: readonly SegmentedControlOption<QuicMode>[] = [
  { value: 'reject', label: '拦截 QUIC' },
  { value: 'allow', label: '放行 QUIC' },
];

export const APP_ROUTING_MODE_OPTIONS: readonly SegmentedControlOption<AppRoutingMode>[] = [
  { value: 'off', label: '全部应用' },
  { value: 'bypass', label: '排除直连' },
  { value: 'allowlist', label: '仅代理选中' },
];

export const CORE_CHANNEL_OPTIONS: readonly SegmentedControlOption<CoreUpdateChannel>[] = [
  { value: 'stable', label: '正式版 (Stable)' },
  { value: 'alpha', label: '测试版 (Alpha)' },
];

export const LOG_LEVEL_OPTIONS: readonly FilterChipOption<CoreLogLevel>[] = [
  { value: 'silent', label: '静默' },
  { value: 'error', label: '错误' },
  { value: 'warning', label: '警告' },
  { value: 'info', label: '信息' },
  { value: 'debug', label: '调试' },
];

export type AdvancedBoolKey =
  | 'ipv6'
  | 'sniffEnabled'
  | 'unifiedDelay'
  | 'tcpConcurrent'
  | 'allowLan';

export const ADVANCED_TOGGLES: readonly {
  key: AdvancedBoolKey;
  title: string;
  description: string;
  ariaLabel: string;
}[] = [
  {
    key: 'ipv6',
    title: 'IPv6 双栈支持',
    description: '默认开启完整双栈；关闭时自动拦截公网 IPv6 防止地址泄漏',
    ariaLabel: '开启 IPv6 双栈支持',
  },
  {
    key: 'sniffEnabled',
    title: '域名识别优化',
    description: '自动识别 TLS / HTTP 流量真实域名，提升国内外分流准确度',
    ariaLabel: '开启域名识别优化',
  },
  {
    key: 'unifiedDelay',
    title: '统一延迟测速',
    description: '消除节点首次握手波动，测速结果更贴近真实访问体验',
    ariaLabel: '开启统一延迟测速',
  },
  {
    key: 'tcpConcurrent',
    title: '多线路并发连接',
    description: '同时尝试节点解析出的多个 IP，自动选用响应最快的一条',
    ariaLabel: '开启多线路并发连接',
  },
  {
    key: 'allowLan',
    title: '允许局域网共享',
    description: '允许同一 Wi-Fi 下的其他设备通过本机端口共享代理',
    ariaLabel: '允许局域网设备共享代理',
  },
];
