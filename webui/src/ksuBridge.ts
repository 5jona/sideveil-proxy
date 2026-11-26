/**
 * KernelSU WebUI JSON-RPC bridge adapter over `sideveil-proxy-daemon rpc` and runtime-aware
 * `BridgeOptions` factory ensuring real devices never fall back to mock handlers.
 */

import {
  type BridgeOptions,
  detectRuntime,
  type ExecOptions,
  type ExecResult,
  ksuExec,
  type MockRpcHandler,
  shellQuote,
} from '@gojona/bridge';
import { resolvePluginOrigin } from '@gojona/sideveil-sdk';
import { PROXY_METHODS } from './generated/proxyContract.ts';
import { PROXY_PLUGIN_MANIFEST } from './manifest.ts';

type MockProxyHandlers = ReturnType<typeof import('./mockProxyBridge.ts').createMockProxyHandlers>;
let mockHandlersPromise: Promise<MockProxyHandlers> | null = null;

function loadMockProxyHandlers(): Promise<MockProxyHandlers> {
  mockHandlersPromise ??= import('./mockProxyBridge.ts').then((m) => m.createMockProxyHandlers());
  return mockHandlersPromise;
}

export const DAEMON_BIN_PATH = '/data/adb/modules/sideveil_proxy/bin/sideveil-proxy-daemon';
export const SERVICE_SCRIPT_PATH = '/data/adb/modules/sideveil_proxy/service.sh';
export const START_DAEMON_COMMAND = `[ -f ${shellQuote(SERVICE_SCRIPT_PATH)} ] || exit 127; nohup /system/bin/sh ${shellQuote(SERVICE_SCRIPT_PATH)} --now >/dev/null 2>&1 </dev/null &`;

const KSU_NOOP_HOST_METHODS = new Set<string>(['haptics.trigger', 'ui.toast']);
const KNOWN_PROXY_METHODS = new Set<string>(Object.values(PROXY_METHODS));

const LONG_KSU_RPC_METHODS = new Set<string>([
  PROXY_METHODS.PROXY_SET_ENABLED,
  PROXY_METHODS.PROXY_ROLLBACK_NETWORK,
  PROXY_METHODS.PROXY_UPDATE_ADVANCED_CONFIG,
  PROXY_METHODS.PROXY_SET_APP_ROUTING,
  PROXY_METHODS.PROXY_TOGGLE_APP_PACKAGE,
  PROXY_METHODS.PROXY_RUN_DIAGNOSTICS,
  PROXY_METHODS.PROXY_TEST_CONNECTIVITY,
  PROXY_METHODS.PROXY_CHECK_EGRESS_IP,
  PROXY_METHODS.PROXY_UPDATE_SUBSCRIPTION,
  PROXY_METHODS.CORE_CHECK_UPDATE,
  PROXY_METHODS.CORE_START_UPDATE,
  PROXY_METHODS.CORE_ROLLBACK,
  PROXY_METHODS.CORE_RESTORE_BUNDLED,
  PROXY_METHODS.SUBSCRIPTION_IMPORT,
  PROXY_METHODS.SUBSCRIPTION_REFRESH,
  PROXY_METHODS.SUBSCRIPTION_SELECT,
  PROXY_METHODS.SUBSCRIPTION_DELETE,
  PROXY_METHODS.NODES_TEST_DELAY,
  PROXY_METHODS.NODES_TEST_GROUP_DELAY,
]);

const DEFAULT_KSU_RPC_TIMEOUT_MS = 12_000;
const LONG_KSU_RPC_TIMEOUT_MS = 35_000;

/**
 * Strips the `@gojona/bridge` KernelSU `plugin.invoke:` prefix from RPC method names.
 */
export function normalizeKsuRpcMethod(method: string): string {
  return method.startsWith('plugin.invoke:') ? method.slice('plugin.invoke:'.length) : method;
}

/**
 * Encodes an arbitrary JSON-serializable RPC parameter value as UTF-8 Base64 safely
 * (including CJK and astral Unicode characters).
 */
export function encodeParamsBase64(params?: unknown): string {
  const json = JSON.stringify(params ?? {});
  const bytes = new TextEncoder().encode(json);
  let binary = '';
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunkSize));
  }
  return btoa(binary);
}

/**
 * Builds the shell-quoted `sideveil-proxy-daemon rpc` invocation command for KernelSU WebUI.
 */
export function buildKsuRpcCommand(method: string, params?: unknown): string {
  const rpcMethod = normalizeKsuRpcMethod(method);
  const b64 = encodeParamsBase64(params);
  return `${shellQuote(DAEMON_BIN_PATH)} rpc ${shellQuote(rpcMethod)} --params-b64 ${shellQuote(b64)}`;
}

/**
 * Selects an appropriate shell timeout for a KernelSU RPC method.
 */
export function resolveKsuRpcTimeoutMs(method: string): number {
  const rpcMethod = normalizeKsuRpcMethod(method);
  return LONG_KSU_RPC_METHODS.has(rpcMethod) ? LONG_KSU_RPC_TIMEOUT_MS : DEFAULT_KSU_RPC_TIMEOUT_MS;
}

function tryParseJsonRpcEnvelope(stdout: string): Record<string, unknown> | null {
  const trimmed = stdout.trim();
  if (!trimmed) return null;
  try {
    const parsed = JSON.parse(trimmed);
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      return parsed as Record<string, unknown>;
    }
  } catch {
    // Fall back to parsing the last JSON line if stdout contains stray prelude lines.
  }
  const lines = trimmed.split('\n');
  for (let i = lines.length - 1; i >= 0; i -= 1) {
    const line = lines[i]?.trim();
    if (!line?.startsWith('{')) continue;
    try {
      const parsed = JSON.parse(line);
      if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
        return parsed as Record<string, unknown>;
      }
    } catch {
      // Keep scanning upward.
    }
  }
  return null;
}

function createCodedError(message: string, code?: number): Error {
  const err = new Error(message);
  if (typeof code === 'number' && Number.isFinite(code)) {
    Object.assign(err, { code });
  }
  return err;
}

/**
 * Parses `sideveil-proxy-daemon rpc` command output into the JSON-RPC `result` or throws a
 * typed error preserving JSON-RPC error codes and offline diagnostics.
 */
export function parseKsuRpcOutput(stdout: string, stderr: string, errno: number): unknown {
  const envelope = tryParseJsonRpcEnvelope(stdout);
  if (envelope) {
    const rpcErr = envelope.error;
    if (rpcErr && typeof rpcErr === 'object') {
      const errObj = rpcErr as { message?: unknown; code?: unknown };
      const msg =
        typeof errObj.message === 'string' && errObj.message.trim().length > 0
          ? errObj.message.trim()
          : '代理服务返回错误';
      const code = typeof errObj.code === 'number' ? errObj.code : undefined;
      throw createCodedError(msg, code);
    }
    if (Object.hasOwn(envelope, 'result')) {
      return envelope.result;
    }
  }

  const rawDetail = stderr.trim() || stdout.trim();
  if (errno !== 0) {
    const looksOffline =
      /connection refused|no such file|enoent|socket|connect|not found|not running|offline/i.test(
        rawDetail,
      ) || errno === 127;
    throw createCodedError(
      rawDetail || `代理服务暂不可用（退出码 ${errno}）`,
      looksOffline ? -32010 : undefined,
    );
  }

  throw createCodedError('代理服务返回了无效的 JSON 响应');
}

/**
 * Returns `true` when an RPC error indicates the proxy daemon is stopped or unreachable.
 */
export function isDaemonOfflineError(err: unknown): boolean {
  if (err && typeof err === 'object') {
    const code = (err as { code?: unknown }).code;
    if (code === -32010) return true;
  }
  const msg = err instanceof Error ? err.message : String(err ?? '');
  return /backend (?:is )?offline|daemon disconnected|connection refused|no such file|sideveil-proxy\.sock|socket closed|服务未连接|服务离线|服务暂不可用/i.test(
    msg,
  );
}

/**
 * Creates a `@gojona/bridge` `onKsuRpc` handler backed by `sideveil-proxy-daemon rpc`.
 */
export function createKsuRpcHandler(
  execFn: (cmd: string, options?: ExecOptions) => Promise<ExecResult> = ksuExec,
): MockRpcHandler {
  return async (method: string, params?: unknown) => {
    if (KSU_NOOP_HOST_METHODS.has(method)) {
      return { ok: false };
    }
    const isPluginInvoke = method.startsWith('plugin.invoke:');
    const rpcMethod = normalizeKsuRpcMethod(method);
    if (!isPluginInvoke && !KNOWN_PROXY_METHODS.has(rpcMethod)) {
      throw createCodedError(`Method ${method} is unavailable in KernelSU mode`, -32601);
    }
    const cmd = buildKsuRpcCommand(rpcMethod, params);
    const timeoutMs = resolveKsuRpcTimeoutMs(rpcMethod);
    const res = await execFn(cmd, { timeoutMs });
    return parseKsuRpcOutput(res.stdout, res.stderr, res.errno);
  };
}

/**
 * Builds runtime-safe `BridgeOptions` for SideVeil Drawer (`drawer`) or KernelSU Manager (`manager`).
 * Critically, mock handlers are ONLY attached in browser preview (`mock` / `browser`) runtimes so
 * real `ksu` or `host` devices never silently fall back to synthetic data.
 */
export function createProxyBridgeOptions(surface: 'drawer' | 'manager'): BridgeOptions {
  const runtime = detectRuntime({ allowUrlOverride: false });

  if (runtime === 'ksu') {
    return {
      allowUrlOverride: false,
      mockNamespace: 'sideveil-proxy',
      onKsuRpc: createKsuRpcHandler(),
    };
  }

  if (runtime === 'host') {
    return {
      allowUrlOverride: false,
      allowedOrigins: [resolvePluginOrigin(PROXY_PLUGIN_MANIFEST.id)],
      mockNamespace: 'sideveil-proxy',
    };
  }

  return {
    allowUrlOverride: false,
    ...(surface === 'drawer'
      ? { allowedOrigins: [resolvePluginOrigin(PROXY_PLUGIN_MANIFEST.id)] }
      : {}),
    mockNamespace: 'sideveil-proxy',
    onMockRpc: async (method, params) => (await loadMockProxyHandlers()).onMockRpc(method, params),
    onMockPluginInvoke: async (method, params) =>
      (await loadMockProxyHandlers()).onMockPluginInvoke(method, params),
    onMockExec: async (cmd, options) => (await loadMockProxyHandlers()).onMockExec(cmd, options),
  };
}
