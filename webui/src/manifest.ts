import type { PluginManifest } from '@pochita/sideveil-sdk';
import { PROXY_DEFAULTS } from './generated/proxyContract.ts';

export const PROXY_PLUGIN_ID = PROXY_DEFAULTS.PLUGIN_ID;

export const PROXY_PLUGIN_MANIFEST: PluginManifest = {
  id: PROXY_PLUGIN_ID,
  name: '代理控制',
  version: '0.1.0',
  icon: 'web/icon.svg',
  triggers: {
    packages: [],
    activities: [],
    global: true,
    priority: 18,
  },
  entry: 'web/index.html',
  backend: 'uds-native',
  capabilities: ['haptics'],
  surface: {
    backdrop: 'native-glass',
    presentation: 'drawer',
    crossOriginIsolated: false,
    widthDp: 340,
    heightPercent: 64,
  },
};
