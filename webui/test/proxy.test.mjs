import assert from 'node:assert/strict';
import test from 'node:test';
import {
  GROUP_PREFS_STORAGE_KEY,
  loadGroupPrefs,
  rememberSelectedGroup,
  resolveSelectedGroup,
  saveGroupPrefs,
} from '../src/groupPrefs.ts';
import { createMockProxyHandlers } from '../src/mockProxyBridge.ts';
import {
  formatProtocolBadge,
  formatProxyError,
  patchGroupDelays,
  patchNodeDelay,
  patchSelectedNode,
  sortNodesByDelay,
} from '../src/nodeState.ts';
import { delayTone, formatBytes, formatExpireDate, RPC_METHODS } from '../src/types.ts';

test('formatBytes, formatExpireDate, and delayTone pure helpers', () => {
  assert.equal(formatBytes(0), '0 B');
  assert.equal(formatBytes(-100), '0 B');
  assert.equal(formatBytes(512), '512 B');
  assert.equal(formatBytes(1024), '1.0 KB');
  assert.equal(formatBytes(1024 * 1024 * 15.5), '15.5 MB');
  assert.equal(formatBytes(1024 ** 3 * 128), '128 GB');

  assert.equal(formatExpireDate(null), '长期有效');
  assert.equal(formatExpireDate(0), '长期有效');
  assert.equal(formatExpireDate(1893456000), '2030-01-01');

  assert.equal(delayTone(null), 'neutral');
  assert.equal(delayTone(0), 'danger');
  assert.equal(delayTone(45), 'success');
  assert.equal(delayTone(149), 'success');
  assert.equal(delayTone(150), 'warning');
  assert.equal(delayTone(349), 'warning');
  assert.equal(delayTone(350), 'danger');
});

test('createMockProxyHandlers end-to-end RPC workflow', () => {
  const { onMockRpc, onMockPluginInvoke } = createMockProxyHandlers();

  const hostConfig = onMockRpc('config.get');
  assert.deepEqual(hostConfig, {
    panel: { themeId: 'coloros-glass', colorMode: 'system' },
  });

  const initialStatus = onMockPluginInvoke(RPC_METHODS.PROXY_GET_STATUS);
  assert.equal(initialStatus.running, true);
  assert.equal(initialStatus.proxyMode, 'rule');
  assert.equal(initialStatus.routingMode, 'tun');
  assert.equal(initialStatus.mixedPort, 7890);
  assert.equal(initialStatus.autoUpdateHours, 24);

  // Import a synthetic subscription URL and verify redaction
  const importRes = onMockPluginInvoke(RPC_METHODS.SUBSCRIPTION_IMPORT, {
    name: '测试合成订阅 C',
    url: 'https://sub.example.invalid/clash?token=synthetic_secret_123',
  });
  assert.equal(importRes.subscription.name, '测试合成订阅 C');
  assert.equal(importRes.subscription.displayUrl, 'https://sub.example.invalid');
  assert.equal(importRes.activeId, importRes.subscription.id);

  // Refresh the newly imported subscription
  const refreshRes = onMockPluginInvoke(RPC_METHODS.SUBSCRIPTION_REFRESH, {
    id: importRes.subscription.id,
  });
  assert.equal(refreshRes.subscription.id, importRes.subscription.id);
  assert.equal(refreshRes.subscription.lastError ?? null, null);

  // Select and delete subscriptions
  const selectSubRes = onMockPluginInvoke(RPC_METHODS.SUBSCRIPTION_SELECT, {
    id: 'sub-demo-a',
  });
  assert.equal(selectSubRes.activeSubscriptionId, 'sub-demo-a');
  assert.equal(selectSubRes.running, true);

  const deleteSubRes = onMockPluginInvoke(RPC_METHODS.SUBSCRIPTION_DELETE, {
    id: importRes.subscription.id,
  });
  assert.equal(
    deleteSubRes.subscriptions.some((s) => s.id === importRes.subscription.id),
    false,
  );

  // Switch proxy mode, routing mode, and auto-update interval
  const globalStatus = onMockPluginInvoke(RPC_METHODS.PROXY_SET_MODE, { mode: 'global' });
  assert.equal(globalStatus.proxyMode, 'global');

  const localRoutingStatus = onMockPluginInvoke(RPC_METHODS.PROXY_SET_ROUTING_MODE, {
    routingMode: 'local',
  });
  assert.equal(localRoutingStatus.routingMode, 'local');

  const autoUpdateStatus = onMockPluginInvoke(RPC_METHODS.PROXY_SET_AUTO_UPDATE, { hours: 6 });
  assert.equal(autoUpdateStatus.autoUpdateHours, 6);

  // List nodes, switch node in a selectable group, and run single/group latency tests
  const nodesBefore = onMockPluginInvoke(RPC_METHODS.NODES_LIST);
  assert.equal(nodesBefore.live, true);
  assert.ok(nodesBefore.groups.length >= 3);

  const selectNodeRes = onMockPluginInvoke(RPC_METHODS.NODES_SELECT, {
    group: '节点选择',
    node: '香港 BGP-02',
  });
  assert.equal(selectNodeRes.group, '节点选择');
  assert.equal(selectNodeRes.selected, '香港 BGP-02');

  const singleDelayRes = onMockPluginInvoke(RPC_METHODS.NODES_TEST_DELAY, {
    node: '东京 IEPL-01',
  });
  assert.equal(singleDelayRes.node, '东京 IEPL-01');
  assert.equal(typeof singleDelayRes.delayMs, 'number');
  assert.ok(singleDelayRes.delayMs > 0);

  const groupDelayRes = onMockPluginInvoke(RPC_METHODS.NODES_TEST_GROUP_DELAY, {
    group: '自动选择',
  });
  assert.equal(groupDelayRes.group, '自动选择');
  assert.equal(typeof groupDelayRes.delays['香港 BGP-02'], 'number');

  // Toggle enabled and trigger emergency network rollback
  const stoppedStatus = onMockPluginInvoke(RPC_METHODS.PROXY_SET_ENABLED, { enabled: false });
  assert.equal(stoppedStatus.running, false);

  const restartedStatus = onMockPluginInvoke(RPC_METHODS.PROXY_SET_ENABLED, { enabled: true });
  assert.equal(restartedStatus.running, true);

  const rolledBackStatus = onMockPluginInvoke(RPC_METHODS.PROXY_ROLLBACK_NETWORK);
  assert.equal(rolledBackStatus.running, false);
  assert.equal(rolledBackStatus.fallbackActive, false);
});

test('mockProxyBridge offline preview, offline pre-selection, and no-subscription guard', () => {
  const { onMockPluginInvoke } = createMockProxyHandlers();

  // Stop proxy while an active subscription still exists
  const stopped = onMockPluginInvoke(RPC_METHODS.PROXY_SET_ENABLED, { enabled: false });
  assert.equal(stopped.running, false);
  assert.ok(stopped.activeSubscriptionId !== null);

  // Offline nodes.list returns static preview groups with live: false and null delays
  const offlineNodes = onMockPluginInvoke(RPC_METHODS.NODES_LIST);
  assert.equal(offlineNodes.live, false);
  assert.ok(offlineNodes.groups.length >= 3);
  for (const group of offlineNodes.groups) {
    for (const node of group.nodes) {
      assert.equal(node.delayMs ?? null, null);
    }
  }

  // Offline nodes.select succeeds and persists pre-selection across offline & live listings
  const preselect = onMockPluginInvoke(RPC_METHODS.NODES_SELECT, {
    group: '节点选择',
    node: '新加坡 CN2-01',
  });
  assert.equal(preselect.group, '节点选择');
  assert.equal(preselect.selected, '新加坡 CN2-01');

  const offlineAfterSelect = onMockPluginInvoke(RPC_METHODS.NODES_LIST);
  assert.equal(offlineAfterSelect.live, false);
  assert.equal(
    offlineAfterSelect.groups.find((g) => g.name === '节点选择')?.selected,
    '新加坡 CN2-01',
  );

  // Delay tests reject when proxy is offline
  assert.throws(() => onMockPluginInvoke(RPC_METHODS.NODES_TEST_DELAY, { node: '东京 IEPL-01' }));
  assert.throws(() =>
    onMockPluginInvoke(RPC_METHODS.NODES_TEST_GROUP_DELAY, { group: '节点选择' }),
  );

  // Delete all subscriptions -> empty nodes.list and proxy.setEnabled(true) throws
  const subs = onMockPluginInvoke(RPC_METHODS.SUBSCRIPTION_LIST).subscriptions;
  for (const sub of subs) {
    onMockPluginInvoke(RPC_METHODS.SUBSCRIPTION_DELETE, { id: sub.id });
  }
  const emptyStatus = onMockPluginInvoke(RPC_METHODS.PROXY_GET_STATUS);
  assert.equal(emptyStatus.activeSubscriptionId ?? null, null);
  assert.equal(emptyStatus.running, false);

  const emptyNodes = onMockPluginInvoke(RPC_METHODS.NODES_LIST);
  assert.equal(emptyNodes.live, false);
  assert.deepEqual(emptyNodes.groups, []);

  assert.throws(() => onMockPluginInvoke(RPC_METHODS.PROXY_SET_ENABLED, { enabled: true }), /订阅/);
});

test('nodeState pure helpers: protocol badges, in-place patches, delay sorting, and errors', () => {
  assert.equal(formatProtocolBadge('Hysteria2'), 'Hy2');
  assert.equal(formatProtocolBadge('Shadowsocks'), 'SS');
  assert.equal(formatProtocolBadge('ss'), 'SS');
  assert.equal(formatProtocolBadge('ShadowsocksR'), 'SSR');
  assert.equal(formatProtocolBadge('vless'), 'VLESS');
  assert.equal(formatProtocolBadge('vmess'), 'VMess');
  assert.equal(formatProtocolBadge('trojan'), 'Trojan');
  assert.equal(formatProtocolBadge('AnyTLS'), 'AnyTLS');
  assert.equal(formatProtocolBadge('tuic'), 'TUIC');
  assert.equal(formatProtocolBadge('mieru'), 'Mieru');
  assert.equal(formatProtocolBadge('WireGuard'), 'WG');
  assert.equal(formatProtocolBadge('url-test'), '自动');
  assert.equal(formatProtocolBadge('Selector'), '策略');
  assert.equal(formatProtocolBadge('Fallback'), '故障转移');
  assert.equal(formatProtocolBadge('load-balance'), '均衡');
  assert.equal(formatProtocolBadge('Relay'), '链式');
  assert.equal(formatProtocolBadge('DIRECT'), '直连');
  assert.equal(formatProtocolBadge('Reject'), '拒绝');
  assert.equal(formatProtocolBadge('Pass'), '放行');

  const initialGroups = [
    {
      name: '节点选择',
      groupType: 'Selector',
      selected: '节点 A',
      selectable: true,
      nodes: [
        { name: '节点 A', protocol: 'VLESS', delayMs: 180, alive: true },
        { name: '节点 B', protocol: 'Mieru', delayMs: null, alive: true },
        { name: '节点 C', protocol: 'Hysteria2', delayMs: 65, alive: true },
      ],
    },
    {
      name: '自动选择',
      groupType: 'URLTest',
      selected: '节点 C',
      selectable: false,
      nodes: [
        { name: '节点 A', protocol: 'VLESS', delayMs: 180, alive: true },
        { name: '节点 C', protocol: 'Hysteria2', delayMs: 65, alive: true },
      ],
    },
  ];

  // patchSelectedNode preserves unaffected group reference and nodes array reference
  const afterSelect = patchSelectedNode(initialGroups, '节点选择', '节点 B');
  assert.equal(afterSelect[0].selected, '节点 B');
  assert.equal(afterSelect[0].nodes, initialGroups[0].nodes);
  assert.equal(afterSelect[1], initialGroups[1]);
  assert.equal(patchSelectedNode(afterSelect, '节点选择', '节点 B'), afterSelect);

  // patchNodeDelay patches matching node across groups while preserving untouched node references
  const afterSingleDelay = patchNodeDelay(initialGroups, '节点 A', 42, true);
  assert.equal(afterSingleDelay[0].nodes[0].delayMs, 42);
  assert.equal(afterSingleDelay[1].nodes[0].delayMs, 42);
  assert.equal(afterSingleDelay[0].nodes[1], initialGroups[0].nodes[1]);
  assert.equal(afterSingleDelay[0].nodes[2], initialGroups[0].nodes[2]);

  // patchGroupDelays merges valid delays and marks null/0 timeouts as not alive
  const afterGroupDelay = patchGroupDelays(initialGroups, {
    '节点 A': 120,
    '节点 B': null,
    '节点 C': 0,
  });
  assert.deepEqual(
    afterGroupDelay[0].nodes.map((n) => [n.name, n.delayMs ?? null, n.alive]),
    [
      ['节点 A', 120, true],
      ['节点 B', null, false],
      ['节点 C', null, false],
    ],
  );

  // sortNodesByDelay puts ascending valid delays first and keeps untested/timed-out at bottom stably
  const unsorted = [
    { name: '超时节点', protocol: 'SS', delayMs: null, alive: false },
    { name: '高延迟', protocol: 'VLESS', delayMs: 240, alive: true },
    { name: '未测速', protocol: 'Mieru', delayMs: null, alive: true },
    { name: '低延迟', protocol: 'Hysteria2', delayMs: 48, alive: true },
    { name: '中延迟', protocol: 'Trojan', delayMs: 110, alive: true },
  ];
  assert.equal(sortNodesByDelay(unsorted, false), unsorted);
  assert.deepEqual(
    sortNodesByDelay(unsorted, true).map((n) => n.name),
    ['低延迟', '中延迟', '高延迟', '超时节点', '未测速'],
  );

  // formatProxyError localizes common daemon errors and keeps Chinese errors concise
  assert.match(formatProxyError(new Error('RPC timed out after 8000ms')), /超时/);
  assert.match(formatProxyError(new Error('no active subscription selected')), /订阅/);
  assert.match(formatProxyError(new Error('proxy core is not running')), /尚未启动/);
  assert.equal(formatProxyError(new Error('订阅名称不能为空')), '订阅名称不能为空');
});

test('groupPrefs persists per-subscription selected group and sortByDelay resiliently', () => {
  const backing = new Map();
  const mockStorage = {
    getItem: (key) => backing.get(key) ?? null,
    setItem: (key, val) => {
      backing.set(key, val);
    },
  };

  // Unavailable or empty storage falls back safely.
  assert.deepEqual(loadGroupPrefs(null), { selectedGroupBySub: {}, sortByDelay: false });
  assert.deepEqual(loadGroupPrefs(mockStorage), { selectedGroupBySub: {}, sortByDelay: false });

  // Malformed JSON or throwing storage never crashes.
  backing.set(GROUP_PREFS_STORAGE_KEY, '{not-valid-json');
  assert.deepEqual(loadGroupPrefs(mockStorage), { selectedGroupBySub: {}, sortByDelay: false });
  const throwingStorage = {
    getItem: () => {
      throw new Error('blocked');
    },
    setItem: () => {
      throw new Error('quota exceeded');
    },
  };
  assert.deepEqual(loadGroupPrefs(throwingStorage), { selectedGroupBySub: {}, sortByDelay: false });
  saveGroupPrefs({ selectedGroupBySub: { 'sub-a': '流媒体' }, sortByDelay: true }, throwingStorage);

  // Round-trip per-subscription group memory and sortByDelay.
  let prefs = rememberSelectedGroup(loadGroupPrefs(null), 'sub-a', '流媒体');
  prefs = rememberSelectedGroup(prefs, 'sub-b', '自动选择');
  prefs = { ...prefs, sortByDelay: true };
  saveGroupPrefs(prefs, mockStorage);

  const restored = loadGroupPrefs(mockStorage);
  assert.equal(restored.sortByDelay, true);
  assert.equal(restored.selectedGroupBySub['sub-a'], '流媒体');
  assert.equal(restored.selectedGroupBySub['sub-b'], '自动选择');

  const subAGroups = [
    { name: '节点选择', groupType: 'Selector', selected: 'A', selectable: true, nodes: [] },
    { name: '流媒体', groupType: 'Selector', selected: 'B', selectable: true, nodes: [] },
  ];
  const subCGroups = [
    { name: '默认组', groupType: 'Selector', selected: 'C', selectable: true, nodes: [] },
  ];

  // Restores remembered group for sub-a even when currentSelection is null (drawer reopened).
  assert.equal(resolveSelectedGroup(subAGroups, null, restored, 'sub-a'), '流媒体');
  // Falls back cleanly to groups[0].name when remembered group is absent in another subscription.
  assert.equal(resolveSelectedGroup(subCGroups, '流媒体', restored, 'sub-c'), '默认组');
  assert.equal(resolveSelectedGroup([], '流媒体', restored, 'sub-a'), null);
});

test('mockProxyBridge handles advanced config and smart toggle settings lifecycle', () => {
  const { onMockPluginInvoke } = createMockProxyHandlers();

  const initial = onMockPluginInvoke(RPC_METHODS.PROXY_GET_SETTINGS);
  assert.equal(initial.advanced.tunStack, 'mixed');
  assert.equal(initial.advanced.sniffEnabled, true);
  assert.equal(initial.advanced.ipv6, true);
  assert.equal(initial.advanced.quicMode, 'reject');
  assert.equal(initial.advanced.dnsEnhancedMode, 'fake-ip');
  assert.equal(initial.smartToggle.enabled, false);
  assert.deepEqual(initial.appRouting, { mode: 'off', packages: [] });

  const updatedAdv = onMockPluginInvoke(RPC_METHODS.PROXY_UPDATE_ADVANCED_CONFIG, {
    tunStack: 'mixed',
    dnsEnhancedMode: 'redir-host',
    sniffEnabled: true,
    allowLan: true,
    mixedPort: 7898,
  });
  assert.equal(updatedAdv.advanced.tunStack, 'mixed');
  assert.equal(updatedAdv.advanced.dnsEnhancedMode, 'redir-host');
  assert.equal(updatedAdv.advanced.sniffEnabled, true);
  assert.equal(updatedAdv.advanced.allowLan, true);
  assert.equal(updatedAdv.advanced.mixedPort, 7898);
  assert.equal(onMockPluginInvoke(RPC_METHODS.PROXY_GET_STATUS).mixedPort, 7898);

  // Add current mock SSID ('Cafe-Guest') to trusted list and evaluate -> auto-pauses proxy.
  onMockPluginInvoke(RPC_METHODS.PROXY_UPDATE_SMART_TOGGLE, {
    enabled: true,
    trustedSsids: ['HomeWifi-5G', 'Cafe-Guest'],
    autoDisableOnLan: true,
    autoEnableOutsideLan: true,
  });
  const paused = onMockPluginInvoke(RPC_METHODS.PROXY_EVALUATE_SMART_TOGGLE);
  assert.equal(paused.smartState.environment, 'trusted_wifi');
  assert.equal(paused.smartState.autoPaused, true);
  assert.equal(onMockPluginInvoke(RPC_METHODS.PROXY_GET_STATUS).running, false);

  // Remove 'Cafe-Guest' from trusted list and re-evaluate -> auto-resumes proxy.
  onMockPluginInvoke(RPC_METHODS.PROXY_UPDATE_SMART_TOGGLE, {
    trustedSsids: ['HomeWifi-5G'],
  });
  const resumed = onMockPluginInvoke(RPC_METHODS.PROXY_EVALUATE_SMART_TOGGLE);
  assert.equal(resumed.smartState.environment, 'external');
  assert.equal(resumed.smartState.autoPaused, false);
  assert.equal(onMockPluginInvoke(RPC_METHODS.PROXY_GET_STATUS).running, true);
});
