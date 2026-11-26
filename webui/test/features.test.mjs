import assert from 'node:assert/strict';
import test from 'node:test';
import {
  applyToggleAppPackage,
  isPackageRouted,
  isValidPackageName,
  sanitizePackageList,
} from '../src/appRoutingHelpers.ts';
import {
  computeCoreUpdatePercent,
  formatCheckedTime,
  formatCoreUpdatePhaseLabel,
  formatEgressLocation,
  isCoreUpdateActive,
  localizeSiteDetail,
  maskIpAddress,
  siteLatencyTone,
} from '../src/connectivityHelpers.ts';
import { formatExpireCountdown, formatSpeed } from '../src/formatters.ts';
import {
  buildKsuRpcCommand,
  createKsuRpcHandler,
  encodeParamsBase64,
  isDaemonOfflineError,
  normalizeKsuRpcMethod,
  parseKsuRpcOutput,
  START_DAEMON_COMMAND,
} from '../src/ksuBridge.ts';
import { createMockProxyHandlers } from '../src/mockProxyBridge.ts';
import { filterNodes, isNodeUnavailable } from '../src/nodeState.ts';
import { resolveHostColorMode } from '../src/themeHelpers.ts';
import { isProxyTabId, RPC_METHODS } from '../src/types.ts';

test('formatSpeed, formatExpireCountdown, and isProxyTabId helpers', () => {
  assert.equal(formatSpeed(0), '0 B/s');
  assert.equal(formatSpeed(1024 * 12.4), '12.4 KB/s');
  assert.equal(formatSpeed(1024 * 1024 * 1.2), '1.2 MB/s');

  const baseNowMs = 1_700_000_000_000;
  assert.equal(formatExpireCountdown(null, baseNowMs), null);
  assert.equal(formatExpireCountdown(0, baseNowMs), null);
  assert.equal(formatExpireCountdown(1_699_999_000, baseNowMs), '已到期');
  assert.equal(formatExpireCountdown(1_700_010_000, baseNowMs), '不足 1 天');
  assert.equal(formatExpireCountdown(1_700_000_000 + 86_400 * 15, baseNowMs), '剩余 15 天');

  assert.equal(isProxyTabId('nodes'), true);
  assert.equal(isProxyTabId('activity'), true);
  assert.equal(isProxyTabId('subscriptions'), true);
  assert.equal(isProxyTabId('settings'), true);
  assert.equal(isProxyTabId('unknown'), false);
});

test('filterNodes filters by node name, raw protocol, badge, and unavailable state', () => {
  const nodes = [
    { name: '香港 BGP-02', protocol: 'Hysteria2', delayMs: 38, alive: true },
    { name: '东京 IEPL-01', protocol: 'VLESS', delayMs: 52, alive: true },
    { name: '离线超时节点', protocol: 'Trojan', alive: false },
    { name: '零延迟异常节点', protocol: 'Shadowsocks', delayMs: 0, alive: true },
  ];

  assert.equal(isNodeUnavailable(nodes[0]), false);
  assert.equal(isNodeUnavailable(nodes[2]), true);
  assert.equal(isNodeUnavailable(nodes[3]), true);

  assert.deepEqual(
    filterNodes(nodes, 'hy2', false, true).map((n) => n.name),
    ['香港 BGP-02'],
  );
  assert.deepEqual(
    filterNodes(nodes, 'vless', false, true).map((n) => n.name),
    ['东京 IEPL-01'],
  );
  assert.deepEqual(
    filterNodes(nodes, '', true, true).map((n) => n.name),
    ['香港 BGP-02', '东京 IEPL-01'],
  );
  assert.equal(filterNodes(nodes, '', true, false).length, 4);
});

test('appRoutingHelpers validate, sanitize, and toggle per-app split-tunneling consistently', () => {
  assert.equal(isValidPackageName('com.example.bank'), true);
  assert.equal(isValidPackageName('org.demo_app.v2'), true);
  assert.equal(isValidPackageName('invalid package'), false);
  assert.equal(isValidPackageName('singleword'), false);

  assert.deepEqual(sanitizePackageList([' com.a.app ', 'com.a.app', 'bad name', '', 'com.b.app']), [
    'com.a.app',
    'com.b.app',
  ]);

  const off = { mode: 'off', packages: [] };
  assert.equal(isPackageRouted(off, 'com.example.bank'), true);
  const bypassed = applyToggleAppPackage(off, 'com.example.bank');
  assert.deepEqual(bypassed, { mode: 'bypass', packages: ['com.example.bank'] });
  assert.equal(isPackageRouted(bypassed, 'com.example.bank'), false);
  assert.equal(isPackageRouted(bypassed, 'com.other.app'), true);

  const unbypassed = applyToggleAppPackage(bypassed, 'com.example.bank');
  assert.deepEqual(unbypassed, { mode: 'bypass', packages: [] });
  assert.equal(isPackageRouted(unbypassed, 'com.example.bank'), true);

  const allow = { mode: 'allowlist', packages: ['com.example.chat'] };
  assert.equal(isPackageRouted(allow, 'com.example.chat'), true);
  assert.equal(isPackageRouted(allow, 'com.example.bank'), false);
  const addedAllow = applyToggleAppPackage(allow, 'com.example.bank');
  assert.deepEqual(addedAllow.packages, ['com.example.chat', 'com.example.bank']);
});

test('connectivityHelpers mask IPs, localize probe details, and format core update phases', () => {
  assert.equal(maskIpAddress('198.51.100.1'), '198.51.*.*');
  assert.equal(maskIpAddress('2001:db8:85a3::1'), '2001:db8:****:****');
  assert.equal(maskIpAddress(undefined), '未知');

  assert.equal(formatEgressLocation({ ok: true, country: 'JP', city: 'Tokyo' }), 'JP · Tokyo');
  assert.equal(
    localizeSiteDetail({
      id: 'claude',
      name: 'Claude',
      category: 'ai',
      status: 'restricted',
      detail: 'Region or ASN restricted',
    }),
    '区域受限',
  );
  assert.equal(isCoreUpdateActive('downloading'), true);
  assert.equal(isCoreUpdateActive('succeeded'), false);
  assert.equal(computeCoreUpdatePercent(5_242_880, 10_485_760), 50);
  assert.match(formatCoreUpdatePhaseLabel('downloading', 5_242_880, 10_485_760), /50%/);

  assert.equal(siteLatencyTone(null), 'neutral');
  assert.equal(siteLatencyTone(0), 'danger');
  assert.equal(siteLatencyTone(470), 'success');
  assert.equal(siteLatencyTone(999), 'success');
  assert.equal(siteLatencyTone(1000), 'warning');
  assert.equal(siteLatencyTone(2499), 'warning');
  assert.equal(siteLatencyTone(2500), 'danger');

  assert.equal(formatCheckedTime(null), null);
  assert.equal(formatCheckedTime(0), null);
  assert.match(formatCheckedTime(Date.UTC(2026, 10, 25, 15, 5)) ?? '', /^\d{2}:\d{2}$/);

  assert.equal(resolveHostColorMode('system', 'dark', true), 'dark');
  assert.equal(resolveHostColorMode('system', 'light', true), 'light');
  assert.equal(resolveHostColorMode('system', null, true), 'system');
  assert.equal(resolveHostColorMode('light', 'dark', true), 'light');
  assert.equal(resolveHostColorMode('dark', 'light', true), 'dark');
  assert.equal(resolveHostColorMode('system', 'dark', false), 'system');
});

test('ksuBridge encodes Unicode params safely and parses daemon JSON-RPC envelopes', async () => {
  assert.equal(normalizeKsuRpcMethod('plugin.invoke:proxy.getStatus'), 'proxy.getStatus');
  assert.equal(normalizeKsuRpcMethod('proxy.setMode'), 'proxy.setMode');

  const b64 = encodeParamsBase64({ group: '节点选择', node: '香港 BGP-02' });
  const decoded = JSON.parse(Buffer.from(b64, 'base64').toString('utf8'));
  assert.deepEqual(decoded, { group: '节点选择', node: '香港 BGP-02' });

  const cmd = buildKsuRpcCommand('plugin.invoke:nodes.select', { group: '节点选择' });
  assert.match(cmd, /sideveil-proxy-daemon.*rpc 'nodes\.select' --params-b64/);

  const ok = parseKsuRpcOutput('{"jsonrpc":"2.0","id":1,"result":{"running":true}}', '', 0);
  assert.deepEqual(ok, { running: true });

  assert.throws(
    () =>
      parseKsuRpcOutput(
        '{"jsonrpc":"2.0","id":1,"error":{"code":-32004,"message":"no active subscription"}}',
        '',
        0,
      ),
    (err) =>
      err instanceof Error && err.code === -32004 && /no active subscription/.test(err.message),
  );

  let caughtOffline = null;
  try {
    parseKsuRpcOutput('', 'connect /data/adb/sideveil/run/sideveil-proxy.sock: No such file', 1);
  } catch (err) {
    caughtOffline = err;
  }
  assert.ok(caughtOffline);
  assert.equal(isDaemonOfflineError(caughtOffline), true);

  let execCalls = 0;
  const handler = createKsuRpcHandler(async () => {
    execCalls += 1;
    return {
      errno: 0,
      stdout: '{"jsonrpc":"2.0","id":1,"result":{"proxyRunning":true,"sites":[]}}',
      stderr: '',
    };
  });
  const res = await handler('plugin.invoke:proxy.testConnectivity', {});
  assert.deepEqual(res, { proxyRunning: true, sites: [] });
  assert.equal(execCalls, 1);

  assert.deepEqual(await handler('haptics.trigger', { kind: 'tick' }), { ok: false });
  assert.equal(execCalls, 1);

  await assert.rejects(
    () => handler('clipboard.get'),
    (err) => err instanceof Error && err.code === -32601,
  );
  assert.equal(execCalls, 1);

  assert.match(
    START_DAEMON_COMMAND,
    /nohup \/system\/bin\/sh .*service\.sh.* --now >\/dev\/null 2>&1 <\/dev\/null &$/,
  );
});

test('mockProxyBridge handles traffic, connections, diagnostics, connectivity matrix, and egress IP', () => {
  const { invoke } = createMockProxyHandlers();

  const traffic = invoke(RPC_METHODS.PROXY_GET_TRAFFIC);
  assert.ok(traffic.upBps > 0);
  assert.ok(traffic.downBps > 0);
  assert.ok(traffic.activeConnections >= 3);

  const filtered = invoke(RPC_METHODS.PROXY_LIST_CONNECTIONS, { search: 'mtalk', limit: 10 });
  assert.equal(filtered.totalCount, 1);
  assert.equal(filtered.connections[0].host, 'mtalk.google.com:5228');

  const closed = invoke(RPC_METHODS.PROXY_CLOSE_CONNECTIONS);
  assert.equal(closed.closed, true);
  assert.equal(invoke(RPC_METHODS.PROXY_LIST_CONNECTIONS, {}).totalCount, 0);

  const diag = invoke(RPC_METHODS.PROXY_RUN_DIAGNOSTICS);
  assert.deepEqual(
    diag.items.map((item) => item.id),
    ['private_dns', 'routing_rule', 'geodata', 'dns_hijack', 'google_204', 'fcm_5228'],
  );

  const conn = invoke(RPC_METHODS.PROXY_TEST_CONNECTIVITY);
  assert.equal(conn.proxyRunning, true);
  assert.ok(conn.sites.length >= 6);

  const egress = invoke(RPC_METHODS.PROXY_CHECK_EGRESS_IP);
  assert.equal(egress.proxy.ok, true);
  assert.equal(egress.direct.ok, true);
});

test('mockProxyBridge handles appRouting, quicMode, and updateSubscription mutations', () => {
  const { invoke } = createMockProxyHandlers();

  const adv = invoke(RPC_METHODS.PROXY_UPDATE_ADVANCED_CONFIG, { quicMode: 'allow' });
  assert.equal(adv.advanced.quicMode, 'allow');

  const routed = invoke(RPC_METHODS.PROXY_SET_APP_ROUTING, {
    mode: 'bypass',
    packages: ['com.example.bank', 'com.example.bank', 'com.example.pay'],
  });
  assert.deepEqual(routed.appRouting, {
    mode: 'bypass',
    packages: ['com.example.bank', 'com.example.pay'],
  });

  const toggled = invoke(RPC_METHODS.PROXY_TOGGLE_APP_PACKAGE, {
    packageName: 'com.example.bank',
  });
  assert.deepEqual(toggled.appRouting.packages, ['com.example.pay']);

  const updatedSub = invoke(RPC_METHODS.PROXY_UPDATE_SUBSCRIPTION, {
    id: 'sub-demo-a',
    name: '已重命名线路 A',
    url: 'https://renamed.example.invalid/sub?token=synthetic_secret',
  });
  assert.equal(updatedSub.subscription.name, '已重命名线路 A');
  assert.equal(updatedSub.subscription.displayUrl, 'https://renamed.example.invalid');

  assert.throws(() => invoke(RPC_METHODS.PROXY_UPDATE_SUBSCRIPTION, { id: 'sub-demo-a' }));
  assert.throws(() => invoke(RPC_METHODS.PROXY_TOGGLE_APP_PACKAGE, { packageName: 'bad pkg' }));
});
