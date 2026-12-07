import type { PluginManifest } from '@gojona/sideveil-sdk';
import { PROXY_DEFAULTS } from './generated/proxyContract.ts';

export const PROXY_PLUGIN_ID = PROXY_DEFAULTS.PLUGIN_ID;

/** SideVeil v1 plugin manifest contract extending SDK {@link PluginManifest}. */
export interface ProxyPluginManifestV1 extends PluginManifest {
  schemaVersion: number;
  apiVersion: number;
  minHostVersion: string;
  description: string;
  defaultEnabled: boolean;
}

export const PROXY_PLUGIN_MANIFEST: ProxyPluginManifestV1 = {
  schemaVersion: 1,
  apiVersion: 1,
  minHostVersion: '0.1.0',
  id: PROXY_PLUGIN_ID,
  name: '代理控制',
  version: '0.3.1',
  description: 'Android 透明代理、节点切换、分应用分流与连通性诊断侧边栏',
  icon: 'web/icon.svg',
  defaultEnabled: true,
  triggers: {
    packages: [],
    activities: [],
    global: true,
    priority: 18,
  },
  entry: 'web/index.html',
  backend: 'uds-native',
  capabilities: ['haptics', 'toast', 'clipboard', 'network-context'],
  surface: {
    backdrop: 'native-glass',
    presentation: 'drawer',
    crossOriginIsolated: false,
    widthDp: 344,
    heightPercent: 68,
  },
};
