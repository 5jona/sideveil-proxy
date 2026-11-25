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
    title: 'Android 私人 DNS',
    hint: '严格私人 DNS（指定主机名 DoT）会绕过 Fake-IP 劫持，建议在系统设置中改为「自动」或「关闭」。',
  },
  routing_rule: {
    title: '内核策略路由与 TUN',
    hint: '检查 pref 9000 策略路由及 sideveil-tun0 双栈网卡状态；异常时可重试 TUN 或执行手动回滚。',
  },
  geodata: {
    title: 'GeoIP / GeoSite 规则库',
    hint: '缺少规则库会影响国内外域名与 IP 分流，建议重新部署模块补齐规则文件。',
  },
  dns_hijack: {
    title: 'DNS 劫持与 Fake-IP',
    hint: '若未命中 Fake-IP（198.18.x / fc00::），多为路由器下发了不可劫持的 DNS、开启了严格私人 DNS 或内核 DNS 端口异常。',
  },
  google_204: {
    title: 'Google 204 代理连通性',
    hint: '通过本地混合端口探测海外连通性；HTTP 502 或超时代表当前所选代理节点不可达。',
  },
  fcm_5228: {
    title: 'Google FCM 推送（5228）',
    hint: '确保当前代理节点放行 TCP 5228 端口，避免系统消息推送断连或延迟。',
  },
};

function translateSummary(id: string, raw: string): string {
  const s = raw.trim();
  if (!s) return '暂无检测摘要';
  if (/[\u4e00-\u9fff]/.test(s)) return s;

  if (id === 'private_dns') {
    if (/opportunistic/i.test(s)) return '私人 DNS 为自动模式（已正常降级走 53 端口劫持）';
    if (/strict private dns|hostname/i.test(s))
      return '已开启严格私人 DNS（指定加密域名，可能绕过代理）';
    if (/is off/i.test(s)) return '私人 DNS 已关闭（无劫持冲突）';
    if (/unable to query/i.test(s)) return '无法读取系统私人 DNS 设置';
  }
  if (id === 'routing_rule') {
    if (/proxy core is stopped/i.test(s)) return '代理内核未启动，策略路由处于空闲状态';
    if (/local proxy mode active/i.test(s))
      return '当前为纯本地代理端口模式（未启用 TUN 透明接管）';
    if (/policy rules|policy routing active/i.test(s))
      return 'TUN 虚拟网卡与 pref 9000 双栈策略路由正常';
    if (/ipv6 tun or policy rule incomplete/i.test(s))
      return 'IPv4 TUN 正常，IPv6 网卡或策略路由不完整';
    if (/missing/i.test(s)) return '缺少 TUN 虚拟网卡或 IPv4 pref 9000 策略路由';
  }
  if (id === 'geodata') {
    if (/present|ready/i.test(s)) return 'GeoIP 与 GeoSite 分流规则库已就绪';
    if (/partially missing/i.test(s)) return '分流规则库部分缺失';
    if (/missing/i.test(s)) return '运行目录缺少 GeoIP / GeoSite 规则库';
  }
  if (id === 'dns_hijack') {
    const fakeMatch = /Fake-IP\s*\(([^)]+)\)/i.exec(s);
    if (fakeMatch) return `Fake-IP 劫持解析正常（${fakeMatch[1]}）`;
    if (/fake-ip dns hijack resolved cleanly/i.test(s)) return 'Fake-IP DNS 劫持解析正常';
    if (/bypass|not fake-ip|non-fake-ip|real ip/i.test(s))
      return 'DNS 解析未命中 Fake-IP（疑似被局域网或系统 DNS 绕过）';
    const ipMatch = /resolved\s*\(([^)]+)\)/i.exec(s);
    if (ipMatch) return `DNS 已解析（${ipMatch[1]}）`;
    if (/timed out/i.test(s)) return 'DNS 解析超时（3 秒无响应）';
    if (/stopped|inactive/i.test(s)) return '代理未启动，DNS 劫持未激活';
    if (/failed|no addresses/i.test(s)) return 'DNS 域名解析失败';
  }
  if (id === 'google_204') {
    if (/http 204.*proxy/i.test(s)) return '经代理访问 Google 204 连通正常';
    if (/http 204.*direct/i.test(s)) return '直连访问 Google 204 连通正常';
    const codeMatch = /http\s+(\d+)/i.exec(s);
    if (codeMatch?.[1] === '502') return '代理内核返回 HTTP 502（所选上游代理节点连接失败）';
    if (codeMatch) return `收到非预期状态码 HTTP ${codeMatch[1]}`;
    if (/not running/i.test(s)) return '代理内核尚未启动';
    if (/local.*port|refused/i.test(s)) return '本地混合代理端口不可达';
    if (/failed|timed out/i.test(s)) return 'Google 204 连通性探测失败或超时';
  }
  if (id === 'fcm_5228') {
    if (/reachable via proxy/i.test(s)) return 'FCM 5228 推送通道经代理连通正常';
    if (/reachable via direct/i.test(s)) return 'FCM 5228 推送通道直连连通正常';
    if (/timed out/i.test(s)) return 'FCM 5228 端口探测超时（4 秒）';
    if (/stopped|skipped/i.test(s)) return '代理未启动，已跳过代理推送探测';
    if (/unreachable|rejected/i.test(s)) return 'FCM 5228 端口连接失败或被节点拒绝';
  }
  return '检测项返回异常，请查看下方技术细节排查';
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
 * Localizes a single `DiagnosticCheckItem` into `zh-CN` labels while preserving redacted technical detail.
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
