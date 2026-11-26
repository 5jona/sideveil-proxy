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

  assert.deepEqual(loadGroupPrefs(null), { selectedGroupBySub: {}, sortByDelay: false });
  assert.deepEqual(loadGroupPrefs(mockStorage), { selectedGroupBySub: {}, sortByDelay: false });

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

  assert.equal(resolveSelectedGroup(subAGroups, null, restored, 'sub-a'), '流媒体');
  assert.equal(resolveSelectedGroup(subCGroups, '流媒体', restored, 'sub-c'), '默认组');
  assert.equal(resolveSelectedGroup([], '流媒体', restored, 'sub-a'), null);
});

test('mockProxyBridge handles advanced config and Mihomo core update / rollback / restoreBundled lifecycle', () => {
  const { onMockPluginInvoke } = createMockProxyHandlers();

  const initial = onMockPluginInvoke(RPC_METHODS.PROXY_GET_SETTINGS);
  assert.equal(initial.advanced.tunStack, 'mixed');
  assert.equal(initial.advanced.sniffEnabled, true);
  assert.equal(initial.advanced.ipv6, true);
  assert.equal(initial.advanced.quicMode, 'reject');
  assert.equal(initial.advanced.dnsEnhancedMode, 'fake-ip');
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

  // Check stable release and run full progress progression.
  const checked = onMockPluginInvoke(RPC_METHODS.CORE_CHECK_UPDATE, {
    channel: 'stable',
    useProxy: true,
  });
  assert.equal(checked.updateAvailable, true);
  assert.equal(checked.latestVersion, 'v1.19.35');

  const started = onMockPluginInvoke(RPC_METHODS.CORE_START_UPDATE, {
    channel: 'stable',
    useProxy: true,
  });
  assert.equal(started.phase, 'downloading');
  assert.ok(started.downloadedBytes > 0);

  const mid = onMockPluginInvoke(RPC_METHODS.CORE_GET_UPDATE_STATUS);
  assert.equal(mid.phase, 'downloading');
  const verifying = onMockPluginInvoke(RPC_METHODS.CORE_GET_UPDATE_STATUS);
  assert.equal(verifying.phase, 'verifying');
  const applying = onMockPluginInvoke(RPC_METHODS.CORE_GET_UPDATE_STATUS);
  assert.equal(applying.phase, 'applying');
  const done = onMockPluginInvoke(RPC_METHODS.CORE_GET_UPDATE_STATUS);
  assert.equal(done.phase, 'succeeded');
  assert.equal(done.info.currentVersion, 'v1.19.35');
  assert.equal(done.info.usingOverride, true);
  assert.equal(done.info.hasBackup, true);

  // Rollback restores previous version and clears backup.
  const rolledBack = onMockPluginInvoke(RPC_METHODS.CORE_ROLLBACK);
  assert.equal(rolledBack.rolledBack, true);
  assert.equal(rolledBack.info.currentVersion, 'v1.19.34');
  assert.equal(rolledBack.info.hasBackup, false);

  // Restore bundled succeeds cleanly.
  const restored = onMockPluginInvoke(RPC_METHODS.CORE_RESTORE_BUNDLED);
  assert.equal(restored.info.currentVersion, restored.info.bundledVersion);
  assert.equal(restored.info.usingOverride, false);
});
