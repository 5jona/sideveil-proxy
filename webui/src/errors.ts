/**
 * User-facing error normalizer translating BridgeRpcError codes and daemon runtime errors
 * into concise Simplified Chinese (`zh-CN`) prompts without raw English or duplicate prefixes.
 */

import { PROXY_ERROR_CODES } from './generated/proxyContract.ts';

const BRIDGE_CODE_SUFFIX_RE = /\s*\(code\s+-?\d+\)\s*$/i;

const ERROR_MESSAGE_RULES: readonly [RegExp, (match: RegExpExecArray) => string][] = [
  [
    /mihomo api returned status (?:502|503|504|408)|error occurred in the delay test/i,
    () => '节点连接超时或不可达',
  ],
  [/timed?\s*out|timeout/i, () => '操作超时，请检查网络或代理状态'],
  [/no active subscription/i, () => '请先导入并启用订阅后再启动代理'],
  [/proxy core is not running|core is not running/i, () => '代理尚未启动，请先开启代理'],
  [/mihomo binary not found/i, () => '未找到 Mihomo 内核文件，请检查模块安装'],
  [/external controller did not become ready/i, () => 'Mihomo 内核启动超时，请检查订阅或端口冲突'],
  [/failed to spawn mihomo/i, () => 'Mihomo 内核启动失败，请检查内核文件权限'],
  [/update.*already in progress/i, () => '内核更新正在进行中，请等待当前任务完成'],
  [/sha256|checksum mismatch|integrity/i, () => '内核安装包校验失败，已自动取消更新'],
  [/no backup|backup.*not found/i, () => '暂无可回退的上一版本内核备份'],
  [
    /release.*not found|github api|failed to fetch release/i,
    () => '检查内核版本失败，请检查网络或尝试开启代理/镜像加速',
  ],
  [/subscription removed during refresh/i, () => '订阅在刷新过程中已被移除'],
  [/subscription not found/i, () => '未找到对应的订阅配置'],
  [/local yaml subscription has no remote url/i, () => '离线粘贴的订阅没有远程链接，无法在线刷新'],
  [/subscription name (?:is required|cannot be empty)/i, () => '订阅名称不能为空'],
  [/subscription url cannot be empty/i, () => '订阅链接不能为空'],
  [/at least one of name or url/i, () => '请至少修改订阅名称或链接'],
  [/either url or rawYaml/i, () => '请提供订阅链接或配置内容'],
  [/valid android packagename/i, () => '请输入有效的 Android 应用包名'],
  [/subscription endpoint returned http\s*(\d+)/i, (m) => `订阅服务器返回异常（HTTP ${m[1]}）`],
  [/payload exceeds 8 mib limit/i, () => '订阅内容超过 8 MiB 安全上限'],
  [/payload is not valid utf-8/i, () => '订阅响应编码无效（非 UTF-8 文本）'],
  [
    /neither non-empty 'proxies' nor 'proxy-providers'|top-level value must be a mapping|failed to parse subscription yaml/i,
    () => '订阅内容格式无效，未解析到有效代理节点',
  ],
  [/invalid (?:subscription|delay probe) url/i, () => '链接格式不合法，请使用有效的 HTTP(S) 地址'],
  [/network request failed|error sending request/i, () => '网络请求失败，请检查网络连接或地址'],
  [
    /backend (?:is )?offline|daemon disconnected|socket closed|connection refused|sideveil-proxy\.sock/i,
    () => '代理服务未连接，请检查服务是否已启动',
  ],
];

const ERROR_CODE_FALLBACKS: Readonly<Record<number, string>> = {
  [PROXY_ERROR_CODES.SUBSCRIPTION_INVALID]: '订阅配置格式无效，请检查订阅内容',
  [PROXY_ERROR_CODES.SUBSCRIPTION_NOT_FOUND]: '未找到对应的订阅配置',
  [PROXY_ERROR_CODES.SUBSCRIPTION_FETCH_FAILED]: '拉取远程订阅失败，请检查网络或订阅链接',
  [PROXY_ERROR_CODES.NO_ACTIVE_SUBSCRIPTION]: '请先导入并启用订阅后再操作',
  [PROXY_ERROR_CODES.CORE_UNAVAILABLE]: '未检测到 Mihomo 内核文件',
  [PROXY_ERROR_CODES.CORE_NOT_RUNNING]: '代理尚未启动，请先开启代理',
  [PROXY_ERROR_CODES.CORE_START_FAILED]: '代理内核启动失败，请检查配置或运行网络测试',
  [PROXY_ERROR_CODES.MIHOMO_API_ERROR]: '代理内核接口调用异常，请重试',
  [PROXY_ERROR_CODES.STATE_IO_ERROR]: '配置保存失败，请检查设备存储空间',
  [-32010]: '代理服务离线，请先启动服务或等待重连',
  [-32011]: '代理服务响应超时，请稍后重试',
};

function extractErrorParts(err: unknown): { raw: string; code: number | null } {
  if (err && typeof err === 'object') {
    const maybeCode = (err as { code?: unknown }).code;
    const code = typeof maybeCode === 'number' && Number.isFinite(maybeCode) ? maybeCode : null;
    const msg =
      err instanceof Error
        ? err.message
        : typeof (err as { message?: unknown }).message === 'string'
          ? ((err as { message: string }).message ?? '')
          : String(err);
    return { raw: msg.replace(BRIDGE_CODE_SUFFIX_RE, '').trim(), code };
  }
  const text = typeof err === 'string' ? err : String(err ?? '');
  return { raw: text.replace(BRIDGE_CODE_SUFFIX_RE, '').trim(), code: null };
}

/**
 * Converts an unknown RPC or runtime error into a concise Simplified Chinese user-facing message.
 */
export function formatProxyError(err: unknown): string {
  const { raw, code } = extractErrorParts(err);
  if (!raw) {
    if (code !== null && ERROR_CODE_FALLBACKS[code]) {
      return ERROR_CODE_FALLBACKS[code];
    }
    return '操作失败，请稍后重试';
  }

  for (const [pattern, formatter] of ERROR_MESSAGE_RULES) {
    const match = pattern.exec(raw);
    if (match) {
      return formatter(match);
    }
  }

  if (/[\u4e00-\u9fff]/.test(raw)) {
    return raw.length > 110 ? `${raw.slice(0, 107)}...` : raw;
  }

  if (code !== null && ERROR_CODE_FALLBACKS[code]) {
    return ERROR_CODE_FALLBACKS[code];
  }

  return '操作未完成，请前往「测试」页运行网络体检查看详情';
}

/**
 * Formats a single-node delay probe failure into a single-prefix Chinese toast message.
 */
export function formatDelayProbeError(err: unknown): string {
  const reason = formatProxyError(err).replace(/^节点测速失败[：:]\s*/, '');
  return `节点测速失败：${reason}`;
}
