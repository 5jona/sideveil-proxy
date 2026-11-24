/**
 * Static UI option descriptors, badge metadata, and SSID parser shared by Settings cards.
 */

import type { FilterChipOption, SegmentedControlOption } from '@gojona/ui';
import type {
  AppRoutingMode,
  CoreLogLevel,
  DnsEnhancedMode,
  QuicMode,
  SmartNetworkEnv,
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
  { value: 'reject', label: '拦截 QUIC（推荐）' },
  { value: 'allow', label: '放行 QUIC' },
];

export const APP_ROUTING_MODE_OPTIONS: readonly SegmentedControlOption<AppRoutingMode>[] = [
  { value: 'off', label: '关闭' },
  { value: 'bypass', label: '绕过直连' },
  { value: 'allowlist', label: '仅代理选中' },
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
    title: 'IPv6 双栈',
    description: '默认开启完整双栈；关闭时主动拒绝公网 IPv6 以防泄漏',
    ariaLabel: '开启 IPv6 双栈',
  },
  {
    key: 'sniffEnabled',
    title: '域名嗅探（Sniffer）',
    description: '默认开启，嗅探 TLS / HTTP / QUIC 真实域名提升分流精度',
    ariaLabel: '开启域名嗅探',
  },
  {
    key: 'unifiedDelay',
    title: '统一延迟（Unified Delay）',
    description: '消除握手耗时波动，测速更稳定',
    ariaLabel: '开启统一延迟',
  },
  {
    key: 'tcpConcurrent',
    title: 'TCP 并发（TCP Concurrent）',
    description: '并发连接多条解析 IP，选取最快链路',
    ariaLabel: '开启 TCP 并发',
  },
  {
    key: 'allowLan',
    title: '允许局域网（Allow LAN）',
    description: '向局域网设备开放本地混合代理端口',
    ariaLabel: '允许局域网设备连接',
  },
];

export const LAN_POLICY_TOGGLES = [
  {
    key: 'autoDisableOnLan',
    title: '局域网内自动暂停',
    description: '检测到 OpenClash 或受信任 Wi-Fi 时暂停本机代理',
    ariaLabel: '局域网内自动暂停代理',
  },
  {
    key: 'autoEnableOutsideLan',
    title: '离开后自动恢复',
    description: '切换至外部网络时恢复自动暂停的代理',
    ariaLabel: '离开局域网后自动恢复代理',
  },
] as const;

export function envBadgeSpec(env: SmartNetworkEnv): {
  label: string;
  variant: 'success' | 'accent' | 'neutral' | 'warning';
} {
  if (env === 'openclash') return { label: '已检测到 OpenClash', variant: 'success' };
  if (env === 'trusted_wifi') return { label: '受信任 Wi-Fi', variant: 'accent' };
  if (env === 'external') return { label: '外部网络', variant: 'neutral' };
  return { label: '未检测', variant: 'warning' };
}

export function parseSsidList(raw: string): string[] {
  return [
    ...new Set(
      raw
        .split(/[,，\n]/)
        .map((s) => s.trim())
        .filter(Boolean),
    ),
  ];
}
