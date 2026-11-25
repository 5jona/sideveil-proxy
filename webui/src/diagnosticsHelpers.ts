/**
 * Causal root-cause analyzer and privacy-redacted report exporter for `proxy.runDiagnostics`.
 */

import {
  type LocalizedDiagnosticItem,
  localizeDiagnosticItem,
  redactDiagnosticText,
} from './diagnosticsLocalizer.ts';
import { evaluateSubscriptionHealth } from './statusHelpers.ts';
import type {
  DiagnosticsResponse,
  ProxyStatusResponse,
  SmartToggleRuntimeState,
  SubscriptionSummary,
} from './types.ts';

export { type LocalizedDiagnosticItem, localizeDiagnosticItem, redactDiagnosticText };

/** Actionable recovery intent surfaced alongside a root-cause diagnostic conclusion. */
export type DiagnosticQuickAction =
  | 'start_proxy'
  | 'switch_rule_mode'
  | 'go_nodes'
  | 'go_subscriptions'
  | 'retry_tun'
  | 'rollback_network';

/** Top-level root-cause summary synthesized from status + 6 diagnostic probe items. */
export interface DiagnosticConclusion {
  tone: 'success' | 'info' | 'warning' | 'danger';
  title: string;
  description: string;
  action?: { kind: DiagnosticQuickAction; label: string };
}

/** Context snapshot supplied to diagnostic root-cause analysis and report export. */
export interface DiagnosticsContext {
  status: ProxyStatusResponse;
  smartState?: SmartToggleRuntimeState | null;
  activeSubscription?: SubscriptionSummary | null;
  activeGroupName?: string | null;
  effectiveChain?: readonly string[];
}

/**
 * Synthesizes an actionable Chinese root-cause conclusion from runtime status and probe results.
 */
export function analyzeDiagnosticsRootCause(
  diagnostics: DiagnosticsResponse,
  ctx: DiagnosticsContext,
): DiagnosticConclusion {
  const { status, smartState, activeSubscription, effectiveChain = [] } = ctx;
  const byId = new Map(diagnostics.items.map((i) => [i.id, i]));
  const google = byId.get('google_204');
  const dns = byId.get('dns_hijack');
  const privDns = byId.get('private_dns');
  const routing = byId.get('routing_rule');
  const leafNode = effectiveChain[effectiveChain.length - 1]?.toUpperCase() ?? '';
  const subAlert = evaluateSubscriptionHealth(activeSubscription);

  if (!status.running) {
    if (smartState?.autoPaused) {
      return {
        tone: 'info',
        title: '当前处于智能环境暂停状态',
        description: '因检测到局域网旁路由或受信任 Wi-Fi，本机代理已自动暂停。',
      };
    }
    return {
      tone: 'warning',
      title: '代理尚未启动',
      description: '当前所有探测均走宿主机直连，Google 204 失败属正常现象；请先开启代理后再诊断。',
      action: { kind: 'start_proxy', label: '启动代理' },
    };
  }

  if (status.proxyMode === 'direct') {
    return {
      tone: 'warning',
      title: '当前处于「直连」代理模式',
      description: '顶栏模式被设为了「直连」，全部流量均绕过代理节点直接联网，请切回「规则」模式。',
      action: { kind: 'switch_rule_mode', label: '切回规则模式' },
    };
  }

  if (leafNode === 'DIRECT' || leafNode === 'REJECT' || leafNode === 'REJECT-DROP') {
    return {
      tone: 'warning',
      title: `当前策略组落到了「${leafNode}」`,
      description: '当前生效节点并非代理服务器，请前往「节点」页切换至可用代理线路。',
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

  if (status.fallbackActive || routing?.status === 'fail') {
    return {
      tone: 'warning',
      title: 'TUN 透明路由未生效（已回退本地端口）',
      description:
        '内核策略路由未接管全机流量，手机应用无法透明走代理；可尝试重试 TUN 或检查其他 VPN / 代理模块冲突。',
      action: { kind: 'retry_tun', label: '重试 TUN 接管' },
    };
  }

  if (dns?.status && dns.status !== 'ok') {
    const isPrivDns = privDns?.status && privDns.status !== 'ok';
    return {
      tone: dns.status === 'fail' ? 'danger' : 'warning',
      title: isPrivDns ? '系统严格私人 DNS 干扰代理劫持' : 'DNS 劫持未命中 Fake-IP 或解析异常',
      description: isPrivDns
        ? '请前往系统「连接与共享 -> 私人 DNS」将其改为「自动」或「关闭」后重试。'
        : '宿主机 DNS 未走 Fake-IP（可能被路由器下发 DNS 绕过或上游 DNS 阻塞），会导致部分应用无法分流。',
    };
  }

  if (google?.status === 'fail') {
    const rawGoogle = `${google.summary} ${google.detail ?? ''}`;
    if (/502|bad gateway|upstream|connect rejected/i.test(rawGoogle)) {
      return {
        tone: 'danger',
        title: '上游代理节点不可达（HTTP 502）',
        description:
          '本地代理端口与路由工作正常，但当前选中的代理服务器握手失败或已离线，请前往「节点」页测速换线。',
        action: { kind: 'go_nodes', label: '前往测速换线' },
      };
    }
    if (/127\.0\.0\.1|connection refused|local.*port/i.test(rawGoogle)) {
      return {
        tone: 'danger',
        title: '本地混合代理端口无响应',
        description: '无法连接本地 Mihomo 混合监听端口，建议执行紧急恢复后重新开启代理。',
        action: { kind: 'rollback_network', label: '紧急恢复并重置' },
      };
    }
    return {
      tone: 'danger',
      title: 'Google 204 经代理探测超时',
      description:
        '透明路由与 DNS 已就绪，但当前代理线路出站超时；请前往「节点」页执行分组测速并切换可用节点。',
      action: { kind: 'go_nodes', label: '前往分组测速' },
    };
  }

  if (status.routingMode === 'local') {
    return {
      tone: 'info',
      title: '本地代理端口连通正常（纯本地模式）',
      description:
        '当前为纯本地端口模式，仅显式配置了 127.0.0.1 代理的应用会走代理；日常全机使用建议切换为 TUN 透明接管。',
    };
  }

  if (diagnostics.items.some((i) => i.status === 'warn')) {
    return {
      tone: 'warning',
      title: '基础连通正常，存在需关注提醒项',
      description: 'Google 204 代理出站可用，建议查看下方带「注意」标记的检查项优化体验。',
    };
  }

  return {
    tone: 'success',
    title: '全链路透明代理与连通性正常',
    description: 'TUN 策略路由、Fake-IP DNS 劫持及 Google / FCM 出站探测全部通过。',
  };
}

/**
 * Formats a privacy-safe, structured plain-text diagnostic report suitable for clipboard sharing.
 */
export function buildDiagnosticReportText(
  diagnostics: DiagnosticsResponse,
  ctx: DiagnosticsContext,
): string {
  const { status, activeGroupName, effectiveChain = [] } = ctx;
  const conclusion = analyzeDiagnosticsRootCause(diagnostics, ctx);
  const lines: string[] = [
    '[SideVeil Proxy 连通性诊断报告]',
    `时间: ${new Date(diagnostics.checkedAtMs).toISOString()}`,
    `状态: running=${status.running}, mode=${status.proxyMode}, routing=${status.routingMode}, fallback=${status.fallbackActive}, port=${status.mixedPort}`,
    `内核: ${status.coreVersion ?? (status.coreAvailable ? '已就绪' : '未就绪')}`,
  ];
  if (activeGroupName) {
    const chainStr = effectiveChain.length > 0 ? effectiveChain.join(' -> ') : '未选择';
    lines.push(`当前策略: ${activeGroupName} -> ${chainStr}`);
  }
  lines.push(`诊断结论: [${conclusion.tone.toUpperCase()}] ${conclusion.title}`);
  lines.push('--- 检查项明细 ---');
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
  return lines.join('\n');
}
