import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  collectFixtureFiles,
  validateFixtureData,
  validateFixtureFile,
} from '@gojona/contracts-gen';
import { PROXY_DEFAULTS, PROXY_METHODS } from '../src/generated/proxyContract.ts';
import { PROXY_PLUGIN_ID, PROXY_PLUGIN_MANIFEST } from '../src/manifest.ts';
import { createMockProxyHandlers } from '../src/mockProxyBridge.ts';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEBUI_ROOT = path.resolve(__dirname, '..');
const REPO_ROOT = path.resolve(WEBUI_ROOT, '..');
const SCHEMA_PATH = path.join(REPO_ROOT, 'contracts/schemas/proxy.schema.json');
const FIXTURES_DIR = path.join(REPO_ROOT, 'contracts/fixtures');

const rootSchema = JSON.parse(fs.readFileSync(SCHEMA_PATH, 'utf8'));

function assertMatchesDef(defName, value, label) {
  const res = validateFixtureData(rootSchema, defName, value, false);
  assert.equal(
    res.ok,
    true,
    `${label} failed schema validation for ${defName}:\n${res.errors.join('\n')}`,
  );
}

test('all golden fixtures under contracts/fixtures pass JSON Schema validation', () => {
  const files = collectFixtureFiles([FIXTURES_DIR]);
  assert.ok(files.length >= 10, `Expected at least 10 golden fixtures, found ${files.length}`);

  for (const file of files) {
    const result = validateFixtureFile(rootSchema, file);
    assert.equal(
      result.ok,
      true,
      `Fixture ${path.relative(REPO_ROOT, file)} [${result.defName}] failed:\n${result.errors.join('\n')}`,
    );
  }
});

test('mockProxyBridge live outputs conform to generated JSON Schema for all 30 RPC methods', () => {
  const { invoke } = createMockProxyHandlers();

  assertMatchesDef(
    'ProxyStatusResponse',
    invoke(PROXY_METHODS.PROXY_GET_STATUS),
    'proxy.getStatus',
  );
  assertMatchesDef(
    'ProxyStatusResponse',
    invoke(PROXY_METHODS.PROXY_SET_MODE, { mode: 'global' }),
    'proxy.setMode',
  );
  assertMatchesDef(
    'ProxyStatusResponse',
    invoke(PROXY_METHODS.PROXY_SET_AUTO_UPDATE, { hours: 12 }),
    'proxy.setAutoUpdate',
  );
  assertMatchesDef(
    'SubscriptionListResponse',
    invoke(PROXY_METHODS.SUBSCRIPTION_LIST),
    'subscription.list',
  );

  const imported = invoke(PROXY_METHODS.SUBSCRIPTION_IMPORT, {
    name: 'Schema Test Sub',
    url: 'https://sub.example.invalid/clash?token=synthetic',
  });
  assertMatchesDef('SubscriptionImportResponse', imported, 'subscription.import');

  assertMatchesDef(
    'SubscriptionRefreshResponse',
    invoke(PROXY_METHODS.PROXY_UPDATE_SUBSCRIPTION, {
      id: imported.subscription.id,
      name: 'Schema Updated Sub',
      url: 'https://updated.example.invalid/clash?token=synthetic',
    }),
    'proxy.updateSubscription',
  );
  assertMatchesDef(
    'SubscriptionRefreshResponse',
    invoke(PROXY_METHODS.SUBSCRIPTION_REFRESH, { id: imported.subscription.id }),
    'subscription.refresh',
  );
  assertMatchesDef(
    'ProxyStatusResponse',
    invoke(PROXY_METHODS.SUBSCRIPTION_SELECT, { id: 'sub-demo-a' }),
    'subscription.select',
  );
  assertMatchesDef(
    'SubscriptionListResponse',
    invoke(PROXY_METHODS.SUBSCRIPTION_DELETE, { id: imported.subscription.id }),
    'subscription.delete',
  );
  assertMatchesDef('NodesListResponse', invoke(PROXY_METHODS.NODES_LIST), 'nodes.list (live)');
  assertMatchesDef(
    'SelectNodeResponse',
    invoke(PROXY_METHODS.NODES_SELECT, { group: '节点选择', node: '香港 BGP-02' }),
    'nodes.select',
  );
  assertMatchesDef(
    'TestDelayResponse',
    invoke(PROXY_METHODS.NODES_TEST_DELAY, { node: '东京 IEPL-01' }),
    'nodes.testDelay',
  );
  assertMatchesDef(
    'TestGroupDelayResponse',
    invoke(PROXY_METHODS.NODES_TEST_GROUP_DELAY, { group: '自动选择' }),
    'nodes.testGroupDelay',
  );
  assertMatchesDef(
    'ConnectivityTestResponse',
    invoke(PROXY_METHODS.PROXY_TEST_CONNECTIVITY),
    'proxy.testConnectivity',
  );
  assertMatchesDef(
    'EgressIpResponse',
    invoke(PROXY_METHODS.PROXY_CHECK_EGRESS_IP),
    'proxy.checkEgressIp',
  );
  assertMatchesDef(
    'CoreUpdateInfo',
    invoke(PROXY_METHODS.CORE_CHECK_UPDATE, { channel: 'stable', useProxy: true }),
    'core.checkUpdate',
  );
  assertMatchesDef(
    'CoreUpdateStatusResponse',
    invoke(PROXY_METHODS.CORE_START_UPDATE, { channel: 'stable', useProxy: true }),
    'core.startUpdate',
  );
  // Step through mock progress to completion so rollback & restoreBundled are valid.
  for (let i = 0; i < 4; i += 1) {
    assertMatchesDef(
      'CoreUpdateStatusResponse',
      invoke(PROXY_METHODS.CORE_GET_UPDATE_STATUS),
      `core.getUpdateStatus#${i + 1}`,
    );
  }
  assertMatchesDef(
    'CoreUpdateStatusResponse',
    invoke(PROXY_METHODS.CORE_ROLLBACK),
    'core.rollback',
  );
  assertMatchesDef(
    'CoreUpdateStatusResponse',
    invoke(PROXY_METHODS.CORE_RESTORE_BUNDLED),
    'core.restoreBundled',
  );
  assertMatchesDef(
    'ProxyStatusResponse',
    invoke(PROXY_METHODS.PROXY_SET_ENABLED, { enabled: false }),
    'proxy.setEnabled(false)',
  );
  assertMatchesDef('NodesListResponse', invoke(PROXY_METHODS.NODES_LIST), 'nodes.list (offline)');
  assertMatchesDef(
    'ProxyStatusResponse',
    invoke(PROXY_METHODS.PROXY_ROLLBACK_NETWORK),
    'proxy.rollbackNetwork',
  );
  assertMatchesDef(
    'ProxySettingsResponse',
    invoke(PROXY_METHODS.PROXY_GET_SETTINGS),
    'proxy.getSettings',
  );
  assertMatchesDef(
    'ProxySettingsResponse',
    invoke(PROXY_METHODS.PROXY_UPDATE_ADVANCED_CONFIG, {
      tunStack: 'mixed',
      dnsEnhancedMode: 'redir-host',
      sniffEnabled: true,
      allowLan: true,
      mixedPort: 7895,
    }),
    'proxy.updateAdvancedConfig',
  );
  assertMatchesDef(
    'ProxySettingsResponse',
    invoke(PROXY_METHODS.PROXY_SET_APP_ROUTING, {
      mode: 'bypass',
      packages: ['com.example.bank'],
    }),
    'proxy.setAppRouting',
  );
  assertMatchesDef(
    'ProxySettingsResponse',
    invoke(PROXY_METHODS.PROXY_TOGGLE_APP_PACKAGE, {
      packageName: 'com.example.chat',
    }),
    'proxy.toggleAppPackage',
  );
  assertMatchesDef(
    'ProxyTrafficResponse',
    invoke(PROXY_METHODS.PROXY_GET_TRAFFIC),
    'proxy.getTraffic',
  );
  assertMatchesDef(
    'ListConnectionsResponse',
    invoke(PROXY_METHODS.PROXY_LIST_CONNECTIONS, { search: 'google', limit: 20 }),
    'proxy.listConnections',
  );
  assertMatchesDef(
    'CloseConnectionsResponse',
    invoke(PROXY_METHODS.PROXY_CLOSE_CONNECTIONS),
    'proxy.closeConnections',
  );
  assertMatchesDef(
    'DiagnosticsResponse',
    invoke(PROXY_METHODS.PROXY_RUN_DIAGNOSTICS),
    'proxy.runDiagnostics',
  );
});

test('PLUGIN_ID and version stay aligned across contracts, manifests, module.prop, webui, and Rust', () => {
  const pluginManifest = JSON.parse(
    fs.readFileSync(path.join(REPO_ROOT, 'module/plugin/manifest.json'), 'utf8'),
  );
  const webuiPkg = JSON.parse(fs.readFileSync(path.join(WEBUI_ROOT, 'package.json'), 'utf8'));
  const moduleProp = fs.readFileSync(path.join(REPO_ROOT, 'module/module.prop'), 'utf8');
  const cargoToml = fs.readFileSync(path.join(REPO_ROOT, 'daemon/Cargo.toml'), 'utf8');
  const rustConsts = fs.readFileSync(
    path.join(REPO_ROOT, 'daemon/crates/proxy-core/src/generated/constants.rs'),
    'utf8',
  );

  const expectedId = PROXY_DEFAULTS.PLUGIN_ID;
  assert.equal(PROXY_PLUGIN_ID, expectedId);
  assert.equal(PROXY_PLUGIN_MANIFEST.id, expectedId);
  assert.equal(pluginManifest.id, expectedId);
  assert.match(
    rustConsts,
    new RegExp(`pub const PLUGIN_ID: &str = "${expectedId.replace('.', '\\.')}";`),
  );

  const moduleVersionMatch = moduleProp.match(/^version=v([0-9]+)\.([0-9]+)\.([0-9]+)$/m);
  const moduleCodeMatch = moduleProp.match(/^versionCode=([0-9]+)$/m);
  assert.ok(moduleVersionMatch, 'module.prop must declare version=vMAJOR.MINOR.PATCH');
  assert.ok(moduleCodeMatch, 'module.prop must declare numeric versionCode');
  const cargoVersionMatch = cargoToml.match(
    /\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m,
  );
  assert.ok(cargoVersionMatch, 'daemon/Cargo.toml must declare workspace.package.version');

  const expectedVersion = pluginManifest.version;
  const moduleVersion = `${moduleVersionMatch[1]}.${moduleVersionMatch[2]}.${moduleVersionMatch[3]}`;
  const expectedCode =
    Number(moduleVersionMatch[1]) * 10000 +
    Number(moduleVersionMatch[2]) * 100 +
    Number(moduleVersionMatch[3]);
  assert.equal(PROXY_PLUGIN_MANIFEST.version, expectedVersion);
  assert.equal(webuiPkg.version, expectedVersion);
  assert.equal(moduleVersion, expectedVersion);
  assert.equal(Number(moduleCodeMatch[1]), expectedCode);
  assert.equal(cargoVersionMatch[1], expectedVersion);
});
