/**
 * Simplified Chinese (`zh-CN`) item localizer and privacy redactor for `DiagnosticCheckItem`.
 */

import type { DiagnosticCheckItem } from './types.ts';

/** Localized single diagnostic item view model. */
export interface LocalizedDiagnosticItem {
  title: string;
  summaryZh: string;
  detailText?: string;
  hint?: string;
}

const ITEM_TITLES: Readonly<Record<string, { title: string; hint: string }>> = {
  private_dns: {
    title: '系统私人 DNS',
    hint: '若在手机系统设置了自定义私人 DNS，可能导致代理无法正常分流，建议改为「自动」或「关闭」。',
  },
  routing_rule: {
    title: '代理透明通道 (TUN)',
    hint: '检查手机透明代理网卡与转发规则；若异常可尝试重启代理或检查是否与其他 VPN 冲突。',
  },
  geodata: {
    title: '分流规则库',
    hint: '缺少国内外分流规则文件会影响自动分流精度，建议重新刷入模块补齐。',
  },
  dns_hijack: {
    title: '域名解析与防泄漏 (DNS)',
    hint: '若未命中代理虚拟地址（Fake-IP），常见原因为开启了自定义私人 DNS 或局域网拦截了 DNS。',
  },
  google_204: {
    title: 'Google 连通性',
    hint: '返回 502 或超时通常说明当前所选代理节点不可用，建议在「节点」页测速更换节点。',
  },
  fcm_5228: {
    title: 'Google 消息推送 (FCM)',
    hint: '确保当前节点支持 5228 端口，避免海外应用通知延迟或收不到推送。',
  },
};

function translateSummary(id: string, raw: string): string {
  const s = raw.trim();
  if (!s) return '暂无检测摘要';
  if (/[\u4e00-\u9fff]/.test(s)) return s;

  if (id === 'private_dns') {
    if (/opportunistic/i.test(s)) return '私人 DNS 为自动模式（兼容代理分流）';
    if (/strict private dns|hostname/i.test(s)) return '已指定加密私人 DNS（可能绕过代理分流）';
    if (/is off/i.test(s)) return '私人 DNS 已关闭（无冲突）';
    if (/unable to query/i.test(s)) return '无法读取系统私人 DNS 设置';
  }
  if (id === 'routing_rule') {
    if (/proxy core is stopped/i.test(s)) return '代理尚未开启，透明通道处于空闲状态';
    if (/policy rules|policy routing active/i.test(s)) return '透明代理虚拟网卡与转发规则正常';
    if (/ipv6 tun or policy rule incomplete/i.test(s)) return 'IPv4 透明代理正常，IPv6 通道不完整';
    if (/missing/i.test(s)) return '未检测到透明代理网卡或转发规则';
  }
  if (id === 'geodata') {
    if (/present|ready/i.test(s)) return '国内外分流规则库已就绪';
    if (/partially missing/i.test(s)) return '分流规则库部分缺失';
    if (/missing/i.test(s)) return '缺少国内外分流规则库文件';
  }
  if (id === 'dns_hijack') {
    const fakeMatch = /Fake-IP\s*\(([^)]+)\)/i.exec(s);
    if (fakeMatch) return `代理 DNS 解析正常（Fake-IP ${fakeMatch[1]}）`;
    if (/fake-ip dns hijack resolved cleanly/i.test(s)) return '代理 DNS 解析正常（Fake-IP）';
    if (/bypass|not fake-ip|non-fake-ip|real ip/i.test(s))
      return '域名解析未经过代理 DNS（疑似被系统或局域网绕过）';
    const ipMatch = /resolved\s*\(([^)]+)\)/i.exec(s);
    if (ipMatch) return `域名已解析（${ipMatch[1]}）`;
    if (/timed out/i.test(s)) return '域名解析超时（3 秒无响应）';
    if (/stopped|inactive/i.test(s)) return '代理未启动，代理 DNS 未激活';
    if (/failed|no addresses/i.test(s)) return '域名解析失败';
  }
  if (id === 'google_204') {
    if (/http 204.*proxy/i.test(s)) return '通过代理访问 Google 正常';
    if (/http 204.*direct/i.test(s)) return '直连访问 Google 正常';
    const codeMatch = /http\s+(\d+)/i.exec(s);
    if (codeMatch?.[1] === '502') return '上游节点连接失败（HTTP 502）';
    if (codeMatch) return `返回异常状态码 HTTP ${codeMatch[1]}`;
    if (/not running/i.test(s)) return '代理尚未启动';
    if (/local.*port|refused/i.test(s)) return '本地代理端口无响应';
    if (/failed|timed out/i.test(s)) return '访问 Google 超时或失败';
  }
  if (id === 'fcm_5228') {
    if (/reachable via proxy/i.test(s)) return '推送通道经代理连接正常';
    if (/reachable via direct/i.test(s)) return '推送通道直连正常';
    if (/timed out/i.test(s)) return '推送通道连接超时（4 秒）';
    if (/stopped|skipped/i.test(s)) return '代理未启动，已跳过检测';
    if (/unreachable|rejected/i.test(s)) return '推送通道连接被拒或不可达';
  }
  return '检测项返回异常，请查看下方详情';
}

/**
 * Redacts URLs containing paths/tokens and bearer secrets from diagnostic strings before output.
 */
export function redactDiagnosticText(raw: string): string {
  return raw
    .replace(/https?:\/\/([^\s/?#]+)\/[^\s)"]*/gi, 'https://$1/[已脱敏]')
    .replace(/\bsv-[0-9a-f]{16,}\b/gi, 'sv-[已脱敏]');
}

/**
 * Localizes a single `DiagnosticCheckItem` into `zh-CN` labels while preserving redacted detail.
 */
export function localizeDiagnosticItem(item: DiagnosticCheckItem): LocalizedDiagnosticItem {
  const meta = ITEM_TITLES[item.id];
  const detailText = item.detail?.trim() ? redactDiagnosticText(item.detail.trim()) : undefined;
  return {
    title: meta?.title ?? item.id,
    summaryZh: translateSummary(item.id, item.summary),
    ...(detailText ? { detailText } : {}),
    ...(item.status !== 'ok' && meta?.hint ? { hint: meta.hint } : {}),
  };
}
