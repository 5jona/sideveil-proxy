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
import { RPC_METHODS } from '../src/types.ts';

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
