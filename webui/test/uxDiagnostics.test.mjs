import assert from 'node:assert/strict';
import test from 'node:test';
import {
  analyzeDiagnosticsRootCause,
  buildDiagnosticReportText,
  localizeDiagnosticItem,
} from '../src/diagnosticsHelpers.ts';
import { formatDelayProbeError, formatProxyError } from '../src/errors.ts';
import { formatUpdatedRelative } from '../src/formatters.ts';
import {
  isBuiltinActionProtocol,
  isNodeUnavailable,
  patchGroupDelays,
  resolveEffectiveChain,
} from '../src/nodeState.ts';
import {
  buildStatusAlertBanner,
  deriveRunState,
  describeRunState,
  evaluateSubscriptionHealth,
  isEffectiveTunMode,
} from '../src/statusHelpers.ts';
import { buildAutoUpdateOptions, detectClipboardImportKind } from '../src/subscriptionHelpers.ts';

function baseStatus(overrides = {}) {
  return {
    running: true,
    coreAvailable: true,
    proxyMode: 'rule',
    routingMode: 'tun',
    fallbackActive: false,
    mixedPort: 7890,
    autoUpdateHours: 24,
    ...overrides,
  };
}

test('deriveRunState, describeRunState, and buildStatusAlertBanner distinguish fallback, crash, direct, and smartPaused', () => {
  const normal = baseStatus();
  assert.equal(deriveRunState(normal), 'running');
  assert.equal(describeRunState(normal).badgeVariant, 'success');
  assert.equal(isEffectiveTunMode(normal), true);
  assert.equal(buildStatusAlertBanner(normal), null);

  // TUN fallback while Mihomo still runs locally
  const fallback = baseStatus({
    fallbackActive: true,
    lastError: 'TUN rollback -> local fallback: canary probe timeout',
  });
  assert.equal(deriveRunState(fallback), 'fallback');
  assert.equal(isEffectiveTunMode(fallback), false);
  const fbPres = describeRunState(fallback);
  assert.equal(fbPres.badgeLabel, '降级本地');
  assert.equal(fbPres.badgeVariant, 'warning');
  const fbBanner = buildStatusAlertBanner(fallback);
  assert.equal(fbBanner?.tone, 'warning');
  assert.equal(fbBanner?.canRetryTun, true);

  // Crashed / stopped with lastError must NOT claim local port is still active
  const crashed = baseStatus({
    running: false,
    fallbackActive: false,
    lastError: 'mihomo (pid=1234) exited unexpectedly: ExitStatus(unix_wait_status(256))',
  });
  assert.equal(deriveRunState(crashed), 'crashed');
  const crashBanner = buildStatusAlertBanner(crashed);
  assert.equal(crashBanner?.tone, 'danger');
  assert.equal(crashBanner?.canRetryTun, false);
  assert.doesNotMatch(crashBanner?.description ?? '', /exited unexpectedly/);

  // Smart auto-paused
  const smartPaused = baseStatus({ running: false });
  const smartState = { environment: 'openclash', autoPaused: true };
  assert.equal(deriveRunState(smartPaused, smartState), 'smartPaused');
  assert.equal(describeRunState(smartPaused, smartState).badgeLabel, '智能暂停');

  // Direct mode warning badge
  const direct = baseStatus({ proxyMode: 'direct' });
  assert.equal(describeRunState(direct).badgeLabel, '全直连中');
  assert.equal(describeRunState(direct).badgeVariant, 'warning');
});

test('evaluateSubscriptionHealth detects unlimited-traffic expiry and quota exhaustion', () => {
  const nowMs = 1_800_000_000_000;
  const unlimitedExpired = {
    id: 'sub-1',
    name: '月付不限流',
    hasRemoteUrl: true,
    nodeCount: 8,
    groupCount: 2,
    updatedAtMs: nowMs,
    userInfo: {
      uploadBytes: 1024,
      downloadBytes: 2048,
      totalBytes: 0,
      expireEpochSecs: 1_799_990_000,
    },
  };
  assert.equal(evaluateSubscriptionHealth(unlimitedExpired, nowMs)?.kind, 'expired');

  const exhausted = {
    ...unlimitedExpired,
    userInfo: {
      uploadBytes: 50_000_000_000,
      downloadBytes: 50_000_000_000,
      totalBytes: 100_000_000_000,
      expireEpochSecs: 1_900_000_000,
    },
  };
  assert.equal(evaluateSubscriptionHealth(exhausted, nowMs)?.kind, 'exhausted');
});

test('resolveEffectiveChain, full-timeout patchGroupDelays, and built-in protocol guards', () => {
  const groups = [
    {
      name: '节点选择',
      groupType: 'Selector',
      selected: '自动选择',
      selectable: true,
      nodes: [
        { name: '自动选择', protocol: 'URLTest', delayMs: 38, alive: true },
        { name: '香港 01', protocol: 'Hysteria2', delayMs: 38, alive: true },
        { name: 'DIRECT', protocol: 'Direct', alive: true },
      ],
    },
    {
      name: '自动选择',
      groupType: 'URLTest',
      selected: '香港 01',
      selectable: false,
      nodes: [{ name: '香港 01', protocol: 'Hysteria2', delayMs: 38, alive: true }],
    },
  ];

  assert.deepEqual(resolveEffectiveChain(groups, '节点选择'), ['自动选择', '香港 01']);
  assert.equal(isBuiltinActionProtocol('DIRECT'), true);
  assert.equal(isBuiltinActionProtocol('Reject-Drop'), true);
  assert.equal(isBuiltinActionProtocol('VLESS'), false);
  assert.equal(isNodeUnavailable({ name: 'DIRECT', protocol: 'Direct', alive: false }), false);

  // Cycle protection never infinite-loops
  const cyclic = [
    { name: 'A', groupType: 'Selector', selected: 'B', selectable: true, nodes: [] },
    { name: 'B', groupType: 'Selector', selected: 'A', selectable: true, nodes: [] },
  ];
  assert.deepEqual(resolveEffectiveChain(cyclic, 'A'), ['B', 'A']);

  // Empty delays `{}` from full-group timeout clears both leaf and nested sub-group stale delays
  const timedOut = patchGroupDelays(groups, {}, '节点选择');
  assert.equal(timedOut[0].nodes[0].delayMs ?? null, null);
  assert.equal(timedOut[0].nodes[0].alive, false);
  assert.equal(timedOut[0].nodes[1].alive, false);
  assert.equal(timedOut[0].nodes[2].alive, true);
});

test('formatProxyError and formatDelayProbeError strip BridgeRpcError codes and localize 504', () => {
  const rpcErr = Object.assign(
    new Error(
      'mihomo api returned status 504: {"message":"An error occurred in the delay test"} (code -32008)',
    ),
    { code: -32008 },
  );
  assert.equal(formatProxyError(rpcErr), '节点连接超时或不可达');
  assert.equal(formatDelayProbeError(rpcErr), '节点测速失败：节点连接超时或不可达');
  assert.doesNotMatch(formatDelayProbeError(rpcErr), /操作失败.*操作失败/);
  assert.doesNotMatch(formatProxyError(rpcErr), /code -32008/);

  const offlineErr = Object.assign(new Error('Plugin backend is offline (code -32010)'), {
    code: -32010,
  });
  assert.match(formatProxyError(offlineErr), /守护进程/);
});

test('analyzeDiagnosticsRootCause and buildDiagnosticReportText localize and redact secrets', () => {
  const diag502 = {
    checkedAtMs: 1_800_000_000_000,
    items: [
      { id: 'private_dns', status: 'ok', summary: 'Private DNS is off' },
      { id: 'routing_rule', status: 'ok', summary: 'TUN policy routing active' },
      { id: 'geodata', status: 'ok', summary: 'GeoIP and GeoSite databases present' },
      { id: 'dns_hijack', status: 'ok', summary: 'DNS resolved via Fake-IP (198.18.0.9)' },
      {
        id: 'google_204',
        status: 'fail',
        summary: 'HTTP 502 via proxy',
        detail: 'http://connectivitycheck.gstatic.com/generate_204',
      },
      { id: 'fcm_5228', status: 'fail', summary: 'FCM port 5228 timed out (4s)' },
    ],
    coreLogTail: [
      'level=warning msg="dial VLESS failed: https://sub.example.invalid/secret?token=abc123 bearer=sv-0123456789abcdef01234567"',
    ],
  };

  const directRoot = analyzeDiagnosticsRootCause(diag502, {
    status: baseStatus({ proxyMode: 'direct' }),
    effectiveChain: ['香港 01'],
  });
  assert.equal(directRoot.action?.kind, 'switch_rule_mode');

  const upstream502 = analyzeDiagnosticsRootCause(diag502, {
    status: baseStatus(),
    activeGroupName: '节点选择',
    effectiveChain: ['自动选择', '失效节点-01'],
  });
  assert.equal(upstream502.tone, 'danger');
  assert.equal(upstream502.action?.kind, 'go_nodes');
  assert.match(upstream502.title, /502/);

  const locItem = localizeDiagnosticItem(diag502.items[3]);
  assert.match(locItem.summaryZh, /Fake-IP/);

  const report = buildDiagnosticReportText(diag502, {
    status: baseStatus(),
    activeGroupName: '节点选择',
    effectiveChain: ['自动选择', '失效节点-01'],
  });
  assert.doesNotMatch(report, /token=abc123/);
  assert.doesNotMatch(report, /sv-0123456789abcdef01234567/);
  assert.match(report, /\[已脱敏\]/);
});

test('subscriptionHelpers and formatUpdatedRelative cover clipboard modes and custom intervals', () => {
  assert.deepEqual(detectClipboardImportKind('https://sub.example.invalid/api/v1?token=mock'), {
    mode: 'url',
    suggestedName: 'sub.example.invalid',
  });
  assert.equal(
    detectClipboardImportKind('vless://00000000-0000-0000-0000-000000000000@example.invalid:443')
      .mode,
    'yaml',
  );
  assert.equal(detectClipboardImportKind('proxies:\n  - name: demo\n').mode, 'yaml');

  const opts = buildAutoUpdateOptions(6);
  assert.deepEqual(
    opts.map((o) => o.value),
    ['0', '6', '12', '24', '72'],
  );

  assert.equal(formatUpdatedRelative(1_000_000, 1_010_000), '刚刚更新');
  assert.equal(formatUpdatedRelative(1_000_000, 1_000_000 + 7_200_000), '2 小时前更新');
});
