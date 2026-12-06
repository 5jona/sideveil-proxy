import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { PROXY_PLUGIN_MANIFEST } from '../src/manifest.ts';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEBUI_ROOT = path.resolve(__dirname, '..');
const REPO_ROOT = path.resolve(WEBUI_ROOT, '..');

function walkFiles(dir, extensions, out = []) {
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (
      entry.name.startsWith('.') ||
      entry.name === 'node_modules' ||
      entry.name === 'target' ||
      entry.name === 'build' ||
      entry.name === 'dist' ||
      entry.name === 'assets'
    ) {
      continue;
    }
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walkFiles(full, extensions, out);
    } else if (extensions.some((ext) => entry.name.endsWith(ext))) {
      out.push(full);
    }
  }
  return out;
}

test('module/plugin/manifest.json aligns 100% with SideVeil v1 schema and webui/src/manifest.ts', () => {
  const manifestPath = path.join(REPO_ROOT, 'module/plugin/manifest.json');
  assert.ok(fs.existsSync(manifestPath), `Missing manifest: ${manifestPath}`);
  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));

  assert.equal(manifest.schemaVersion, 1);
  assert.equal(manifest.apiVersion, 1);
  assert.equal(manifest.schemaVersion, PROXY_PLUGIN_MANIFEST.schemaVersion);
  assert.equal(manifest.apiVersion, PROXY_PLUGIN_MANIFEST.apiVersion);
  assert.equal(manifest.minHostVersion, PROXY_PLUGIN_MANIFEST.minHostVersion);
  assert.equal(manifest.id, PROXY_PLUGIN_MANIFEST.id);
  assert.equal(manifest.name, PROXY_PLUGIN_MANIFEST.name);
  assert.equal(manifest.version, PROXY_PLUGIN_MANIFEST.version);
  assert.equal(manifest.description, PROXY_PLUGIN_MANIFEST.description);
  assert.equal(manifest.icon, PROXY_PLUGIN_MANIFEST.icon);
  assert.equal(manifest.defaultEnabled, PROXY_PLUGIN_MANIFEST.defaultEnabled);
  assert.equal(manifest.entry, PROXY_PLUGIN_MANIFEST.entry);
  assert.equal(manifest.backend, PROXY_PLUGIN_MANIFEST.backend);
  assert.deepEqual(manifest.capabilities, ['haptics', 'toast', 'clipboard', 'network-context']);
  assert.deepEqual(manifest.capabilities, PROXY_PLUGIN_MANIFEST.capabilities);
  assert.deepEqual(manifest.triggers, PROXY_PLUGIN_MANIFEST.triggers);
  assert.deepEqual(manifest.surface, PROXY_PLUGIN_MANIFEST.surface);
  assert.deepEqual(manifest, PROXY_PLUGIN_MANIFEST);
});

test('all source and test files under webui/src, webui/webroot, webui/test, and daemon/crates stay within 400 lines', () => {
  const roots = [
    path.join(WEBUI_ROOT, 'src'),
    path.join(WEBUI_ROOT, 'webroot'),
    path.join(WEBUI_ROOT, 'test'),
    path.join(REPO_ROOT, 'daemon/crates'),
  ];
  const extensions = ['.ts', '.tsx', '.mjs', '.css', '.rs'];
  const violations = [];

  for (const root of roots) {
    for (const file of walkFiles(root, extensions)) {
      const content = fs.readFileSync(file, 'utf8');
      if (file.includes(`${path.sep}generated${path.sep}`) && content.startsWith('// @generated')) {
        continue;
      }
      const lines = content.split('\n').length;
      if (lines > 400) {
        violations.push(`${path.relative(REPO_ROOT, file)} (${lines} lines)`);
      }
    }
  }

  assert.deepEqual(
    violations,
    [],
    `Source/test files exceeding 400-line hard limit:\n${violations.join('\n')}`,
  );
});

test('all authored files under webui/src (excluding generated), webui/webroot, and webui/test stay within 300 lines', () => {
  const generatedDir = path.join(WEBUI_ROOT, 'src/generated');
  const roots = [
    path.join(WEBUI_ROOT, 'src'),
    path.join(WEBUI_ROOT, 'webroot'),
    path.join(WEBUI_ROOT, 'test'),
  ];
  const extensions = ['.ts', '.tsx', '.mjs', '.css'];
  const violations = [];

  for (const root of roots) {
    for (const file of walkFiles(root, extensions)) {
      if (file.startsWith(generatedDir)) continue;
      const raw = fs.readFileSync(file, 'utf8');
      const lines = raw.endsWith('\n') ? raw.split('\n').length - 1 : raw.split('\n').length;
      if (lines > 300) {
        violations.push(`${path.relative(REPO_ROOT, file)} (${lines} lines)`);
      }
    }
  }

  assert.deepEqual(
    violations,
    [],
    `WebUI source/test files exceeding 300-line limit:\n${violations.join('\n')}`,
  );
});

test('webui/src and webui/webroot never access raw bridge globals or hardcodes FPS ceilings', () => {
  const files = [
    ...walkFiles(path.join(WEBUI_ROOT, 'src'), ['.ts', '.tsx', '.css']),
    ...walkFiles(path.join(WEBUI_ROOT, 'webroot'), ['.ts', '.tsx', '.css']),
  ];
  assert.ok(files.length > 0, 'Expected webui source files to exist');

  const forbiddenPatterns = [
    { re: /window\.__(?:GOJONA|POCHITA)_HOST__/g, label: 'direct embedded host global access' },
    { re: /window\.ksu\b/g, label: 'direct window.ksu access' },
    { re: /window\.postMessage\s*\(/g, label: 'raw window.postMessage call' },
    {
      re: /\b(?:fps|measuredFps|refreshRate)\s*=\s*Math\.min\s*\(\s*\d+\s*,|Math\.min\s*\(\s*(?:60|90|120)\s*,/gi,
      label: 'hardcoded FPS/refresh ceiling',
    },
  ];

  for (const file of files) {
    const rel = path.relative(REPO_ROOT, file);
    const content = fs.readFileSync(file, 'utf8');
    for (const { re, label } of forbiddenPatterns) {
      assert.equal(re.test(content), false, `${rel} contains forbidden ${label}`);
    }
  }
});

test('compiled drawer and webroot index.html bundles include color-scheme and theme bootstrap', () => {
  const targets = [
    path.join(REPO_ROOT, 'out/stage/plugin/web/index.html'),
    path.join(REPO_ROOT, 'out/stage/webroot/index.html'),
  ];
  for (const htmlPath of targets) {
    if (!fs.existsSync(htmlPath)) {
      continue;
    }
    const html = fs.readFileSync(htmlPath, 'utf8');
    assert.match(html, /color-scheme/i, `${htmlPath} missing color-scheme declaration`);
    assert.ok(
      html.includes('gojona:color-scheme'),
      `${htmlPath} missing gojona:color-scheme bootstrap`,
    );
  }
});
