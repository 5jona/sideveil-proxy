import assert from 'node:assert/strict';
import test from 'node:test';
import {
  applyToggleAppPackage,
  isPackageRouted,
  isValidPackageName,
  sanitizePackageList,
} from '../src/appRoutingHelpers.ts';
import { formatExpireCountdown, formatSpeed } from '../src/formatters.ts';
import { createMockProxyHandlers } from '../src/mockProxyBridge.ts';
import { filterNodes, isNodeUnavailable } from '../src/nodeState.ts';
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
  // Offline preview preserves all nodes even when hideUnavailable is enabled.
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

  // Off -> all apps routed; toggling without explicit routed switches to bypass mode.
  const off = { mode: 'off', packages: [] };
  assert.equal(isPackageRouted(off, 'com.example.bank'), true);
  const bypassed = applyToggleAppPackage(off, 'com.example.bank');
  assert.deepEqual(bypassed, { mode: 'bypass', packages: ['com.example.bank'] });
  assert.equal(isPackageRouted(bypassed, 'com.example.bank'), false);
  assert.equal(isPackageRouted(bypassed, 'com.other.app'), true);

  // Toggling again in bypass mode restores proxy routing for that app.
  const unbypassed = applyToggleAppPackage(bypassed, 'com.example.bank');
  assert.deepEqual(unbypassed, { mode: 'bypass', packages: [] });
  assert.equal(isPackageRouted(unbypassed, 'com.example.bank'), true);

  // Allowlist mode only routes listed packages.
  const allow = { mode: 'allowlist', packages: ['com.example.chat'] };
  assert.equal(isPackageRouted(allow, 'com.example.chat'), true);
  assert.equal(isPackageRouted(allow, 'com.example.bank'), false);
  const addedAllow = applyToggleAppPackage(allow, 'com.example.bank');
  assert.deepEqual(addedAllow.packages, ['com.example.chat', 'com.example.bank']);
});

test('mockProxyBridge handles traffic, connections, closeConnections, and 6-item diagnostics', () => {
  const { invoke } = createMockProxyHandlers();

  const traffic = invoke(RPC_METHODS.PROXY_GET_TRAFFIC);
  assert.ok(traffic.upBps > 0);
  assert.ok(traffic.downBps > 0);
  assert.ok(traffic.activeConnections >= 3);

  const allConns = invoke(RPC_METHODS.PROXY_LIST_CONNECTIONS, { limit: 10 });
  assert.equal(allConns.totalCount, allConns.connections.length);
  assert.ok(allConns.totalCount >= 3);

  const filtered = invoke(RPC_METHODS.PROXY_LIST_CONNECTIONS, { search: 'mtalk', limit: 10 });
  assert.equal(filtered.totalCount, 1);
  assert.equal(filtered.connections[0].host, 'mtalk.google.com:5228');

  const closed = invoke(RPC_METHODS.PROXY_CLOSE_CONNECTIONS);
  assert.equal(closed.closed, true);
  const afterClose = invoke(RPC_METHODS.PROXY_LIST_CONNECTIONS, {});
  assert.equal(afterClose.totalCount, 0);
  assert.equal(invoke(RPC_METHODS.PROXY_GET_TRAFFIC).activeConnections, 0);

  const diag = invoke(RPC_METHODS.PROXY_RUN_DIAGNOSTICS);
  const ids = diag.items.map((item) => item.id);
  assert.deepEqual(ids, [
    'private_dns',
    'routing_rule',
    'geodata',
    'dns_hijack',
    'google_204',
    'fcm_5228',
  ]);
  assert.ok(diag.items.every((item) => item.status === 'ok'));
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
