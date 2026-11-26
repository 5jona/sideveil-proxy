/**
 * Causal root-cause analyzer and privacy-redacted report exporter for `proxy.runDiagnostics`,
 * multi-site connectivity tests, and egress IP comparisons.
 */

import {
  formatEgressLocation,
  formatSiteProbeName,
  localizeSiteDetail,
  maskIpAddress,
} from './connectivityHelpers.ts';
import {
  type LocalizedDiagnosticItem,
  localizeDiagnosticItem,
  redactDiagnosticText,
} from './diagnosticsLocalizer.ts';
import { evaluateSubscriptionHealth } from './statusHelpers.ts';
import type {
  ConnectivityTestResponse,
  DiagnosticsResponse,
  EgressIpResponse,
  ProxyStatusResponse,
  SubscriptionSummary,
} from './types.ts';

export { type LocalizedDiagnosticItem, localizeDiagnosticItem, redactDiagnosticText };

/** Actionable recovery intent surfaced alongside a root-cause diagnostic conclusion. */
export type DiagnosticQuickAction =
  | 'start_proxy'
  | 'switch_rule_mode'
  | 'go_nodes'
  | 'go_subscriptions'
  | 'rollback_network';

/** Top-level root-cause summary synthesized from status and diagnostic probe items. */
export interface DiagnosticConclusion {
  tone: 'success' | 'info' | 'warning' | 'danger';
  title: string;
  description: string;
  action?: { kind: DiagnosticQuickAction; label: string };
}

/** Context snapshot supplied to diagnostic root-cause analysis and report export. */
export interface DiagnosticsContext {
  status: ProxyStatusResponse;
  activeSubscription?: SubscriptionSummary | null;
  activeGroupName?: string | null;
  effectiveChain?: readonly string[];
  connectivity?: ConnectivityTestResponse | null;
  egressIp?: EgressIpResponse | null;
}

/**
 * Synthesizes an actionable Chinese root-cause conclusion from runtime status and probe results.
 */
export function analyzeDiagnosticsRootCause(
  diagnostics: DiagnosticsResponse,
  ctx: DiagnosticsContext,
): DiagnosticConclusion {
  const { status, activeSubscription, effectiveChain = [] } = ctx;
  const byId = new Map(diagnostics.items.map((i) => [i.id, i]));
  const google = byId.get('google_204');
  const dns = byId.get('dns_hijack');
  const privDns = byId.get('private_dns');
  const routing = byId.get('routing_rule');
  const leafNode = effectiveChain[effectiveChain.length - 1]?.toUpperCase() ?? '';
  const subAlert = evaluateSubscriptionHealth(activeSubscription);

  if (!status.running) {
    return {
      tone: 'warning',
      title: '代理尚未启动',
      description: '当前手机正在使用默认网络，海外站点不可达属正常现象；请开启代理后再测。',
      action: { kind: 'start_proxy', label: '开启代理' },
    };
  }

  if (status.proxyMode === 'direct') {
    return {
      tone: 'warning',
      title: '当前处于「直连」模式',
      description: '全部流量目前均直接联网而不经过代理节点；需要代理时请切回「规则」模式。',
      action: { kind: 'switch_rule_mode', label: '切回规则模式' },
    };
  }

  if (leafNode === 'DIRECT' || leafNode === 'REJECT' || leafNode === 'REJECT-DROP') {
    return {
      tone: 'warning',
      title: `当前策略组落到了「${leafNode}」`,
      description: '当前选中的不是代理节点，请前往「节点」页切换至可用线路。',
      action: { kind: 'go_nodes', label: '前往切换节点' },
    };
  }

  if (subAlert && google?.status === 'fail') {
    return {
      tone: 'danger',
      title: subAlert.kind === 'expired' ? '当前订阅已到期' : '当前订阅流量已耗尽',
      description: subAlert.message,
      action: { kind: 'go_subscriptions', label: '前往订阅管理' },
    };
  }

  if (routing?.status === 'fail') {
    return {
      tone: 'danger',
      title: '代理透明通道 (TUN) 未生效',
      description:
        '透明转发规则未建立，手机应用可能无法走代理；可检查是否与其他 VPN 冲突或重置网络状态后重启。',
      action: { kind: 'rollback_network', label: '重置网络状态' },
    };
  }

  if (dns?.status && dns.status !== 'ok') {
    const isPrivDns = privDns?.status && privDns.status !== 'ok';
    return {
      tone: dns.status === 'fail' ? 'danger' : 'warning',
      title: isPrivDns ? '系统私人 DNS 干扰了代理分流' : '域名解析未走代理 DNS',
      description: isPrivDns
        ? '请前往系统「连接与共享 → 私人 DNS」将其改为「自动」或「关闭」后重试。'
        : '域名解析可能被局域网路由器或系统设置绕过，会导致部分应用无法按规则分流。',
    };
  }

  if (google?.status === 'fail') {
    const rawGoogle = `${google.summary} ${google.detail ?? ''}`;
    if (/502|bad gateway|upstream|connect rejected/i.test(rawGoogle)) {
      return {
        tone: 'danger',
        title: '当前代理节点不可用（HTTP 502）',
        description: '本地通道正常，但所选代理服务器握手失败或已离线，请前往「节点」页测速换线。',
        action: { kind: 'go_nodes', label: '前往测速换线' },
      };
    }
    if (/127\.0\.0\.1|connection refused|local.*port/i.test(rawGoogle)) {
      return {
        tone: 'danger',
        title: '本地代理端口无响应',
        description: '代理内核未正常响应请求，建议先重置网络状态再重新开启代理。',
        action: { kind: 'rollback_network', label: '重置并恢复' },
      };
    }
    return {
      tone: 'danger',
      title: '代理出站连接超时',
      description: '透明通道与 DNS 正常，但当前节点访问海外超时；请前往「节点」页测速并切换线路。',
      action: { kind: 'go_nodes', label: '前往测速换线' },
    };
  }

  if (diagnostics.items.some((i) => i.status === 'warn')) {
    return {
      tone: 'warning',
      title: '基础代理正常，存在可优化提醒',
      description: '海外连通性正常，可查看下方带「注意」标记的体检项进一步排查。',
    };
  }

  return {
    tone: 'success',
    title: '透明代理与网络连通性一切正常',
    description: '代理通道、域名解析、分流规则库及 Google / FCM 均工作正常。',
  };
}

/**
 * Formats a privacy-safe, structured plain-text diagnostic report suitable for clipboard sharing.
 */
export function buildDiagnosticReportText(
  diagnostics: DiagnosticsResponse | null,
  ctx: DiagnosticsContext,
): string {
  const { status, activeGroupName, effectiveChain = [], connectivity, egressIp } = ctx;
  const checkedAt =
    diagnostics?.checkedAtMs ?? connectivity?.checkedAtMs ?? egressIp?.checkedAtMs ?? Date.now();
  const lines: string[] = [
    '[SideVeil Proxy 网络测试报告]',
    `时间: ${new Date(checkedAt).toISOString()}`,
    `状态: running=${status.running}, mode=${status.proxyMode}, port=${status.mixedPort}`,
    `内核: ${status.coreVersion ?? (status.coreAvailable ? '已就绪' : '未就绪')}`,
  ];
  if (activeGroupName) {
    const chainStr = effectiveChain.length > 0 ? effectiveChain.join(' -> ') : '未选择';
    lines.push(`当前策略: ${activeGroupName} -> ${chainStr}`);
  }
  if (connectivity && connectivity.sites.length > 0) {
    lines.push('--- 常用网站连通性 ---');
    for (const site of connectivity.sites) {
      const ms = site.latencyMs != null ? ` ${site.latencyMs}ms` : '';
      const detail = localizeSiteDetail(site);
      lines.push(
        `- [${site.status.toUpperCase()}] ${formatSiteProbeName(site)}:${ms}${detail ? ` (${detail})` : ''}`,
      );
    }
  }
  if (egressIp) {
    lines.push('--- 出口 IP 对比 (已脱敏) ---');
    const formatPath = (label: string, info: EgressIpResponse['proxy']) =>
      info.ok
        ? `- ${label}: ${maskIpAddress(info.ip)} | ${formatEgressLocation(info)}${info.asn ? ` | ${info.asn}` : ''}`
        : `- ${label}: 检测失败`;
    lines.push(formatPath('代理出口', egressIp.proxy));
    lines.push(formatPath('直连出口', egressIp.direct));
  }
  if (diagnostics) {
    const conclusion = analyzeDiagnosticsRootCause(diagnostics, ctx);
    lines.push(`体检结论: [${conclusion.tone.toUpperCase()}] ${conclusion.title}`);
    lines.push('--- 系统体检明细 ---');
    for (const item of diagnostics.items) {
      const loc = localizeDiagnosticItem(item);
      const ms = item.latencyMs != null ? ` (${item.latencyMs}ms)` : '';
      lines.push(`- [${item.status.toUpperCase()}] ${loc.title}: ${loc.summaryZh}${ms}`);
      if (loc.detailText) {
        lines.push(`  detail: ${loc.detailText}`);
      }
    }
    if (diagnostics.coreLogTail && diagnostics.coreLogTail.length > 0) {
      lines.push('--- 内核日志摘要 (脱敏) ---');
      for (const rawLine of diagnostics.coreLogTail.slice(-15)) {
        lines.push(`  ${redactDiagnosticText(rawLine)}`);
      }
    }
  }
  return lines.join('\n');
}
