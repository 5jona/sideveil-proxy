/**
 * User-facing error normalizer translating daemon RPC and runtime errors into concise `zh-CN` prompts.
 */

const ERROR_MESSAGE_RULES: readonly [RegExp, string][] = [
  [/timed?\s*out|timeout/i, '操作超时，请检查网络或内核状态'],
  [/no active subscription/i, '请先导入并启用订阅后再启动代理'],
  [/proxy core is not running|core is not running/i, '代理尚未启动，请先启动代理'],
  [/mihomo binary not found/i, '未找到 Mihomo 内核文件，请检查模块安装'],
  [/external controller did not become ready/i, 'Mihomo 内核启动超时，请稍后重试'],
  [/failed to spawn mihomo/i, 'Mihomo 内核启动失败'],
  [/subscription not found/i, '未找到对应的订阅配置'],
  [/subscription name (?:is required|cannot be empty)/i, '订阅名称不能为空'],
  [/subscription url cannot be empty/i, '订阅链接不能为空'],
  [/at least one of name or url/i, '请至少修改订阅名称或链接'],
  [/either url or rawYaml/i, '请提供订阅链接或配置内容'],
  [/valid android packagename/i, '请输入有效的 Android 应用包名'],
];

/**
 * Converts an unknown RPC or runtime error into a concise Simplified Chinese user-facing message.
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
