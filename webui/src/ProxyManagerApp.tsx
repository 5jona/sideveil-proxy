/**
 * Full-featured KernelSU Manager WebUI (`out/stage/webroot/`) providing 4-tab swipeable navigation
 * across Nodes, Connection Test Center, Subscriptions, and Mihomo Core & Network Settings.
 */

import { SideVeilPluginProvider, usePluginBackendState } from '@gojona/sideveil-sdk';
import {
  AppShell,
  Badge,
  Button,
  StatusBanner,
  Tabs,
  ThemeProvider,
  ToastProvider,
} from '@gojona/ui';
import { Globe, Play, RefreshCw } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { MANAGER_TAB_ORDER, ManagerBottomNav } from './components/ManagerBottomNav.tsx';
import { ProxyManagerTabs } from './components/ProxyManagerTabs.tsx';
import type { DiagnosticQuickAction, DiagnosticsContext } from './diagnosticsHelpers.ts';
import { createProxyBridgeOptions } from './ksuBridge.ts';
import { PROXY_PLUGIN_MANIFEST } from './manifest.ts';
import type { ProxyTabId } from './types.ts';
import { useProxyController } from './useProxyController.ts';

function ProxyManagerWorkbench() {
  const backendState = usePluginBackendState();
  const ctrl = useProxyController({
    surface: 'manager',
    isNativeHost: false,
    backendState,
  });

  const [visitedTabs, setVisitedTabs] = useState<ReadonlySet<ProxyTabId>>(
    () => new Set<ProxyTabId>(['nodes']),
  );

  useEffect(() => {
    setVisitedTabs((prev) => {
      if (prev.has(ctrl.activeTab)) return prev;
      const next = new Set(prev);
      next.add(ctrl.activeTab);
      return next;
    });
  }, [ctrl.activeTab]);

  const isPreview = ctrl.runtimeEnv === 'mock' || ctrl.runtimeEnv === 'browser';
  const showOfflineBanner = !isPreview && !ctrl.daemonOnline;

  const diagnosticsContext = useMemo<DiagnosticsContext>(
    () => ({
      status: ctrl.status,
      activeSubscription: ctrl.activeSubscription,
      activeGroupName: ctrl.activeGroup?.name ?? null,
      effectiveChain: ctrl.effectiveChain,
      connectivity: ctrl.connectivity,
      egressIp: ctrl.egressIp,
    }),
    [
      ctrl.activeGroup?.name,
      ctrl.activeSubscription,
      ctrl.connectivity,
      ctrl.effectiveChain,
      ctrl.egressIp,
      ctrl.status,
    ],
  );

  const handleGoToSubscriptions = useCallback(() => {
    ctrl.handleChangeTab('subscriptions');
  }, [ctrl.handleChangeTab]);

  const handleDiagnosticAction = useCallback(
    (action: DiagnosticQuickAction) => {
      if (action === 'start_proxy') {
        ctrl.handleStartProxy();
      } else if (action === 'switch_rule_mode') {
        ctrl.handleChangeProxyMode('rule');
      } else if (action === 'go_nodes') {
        ctrl.handleChangeTab('nodes');
      } else if (action === 'go_subscriptions') {
        ctrl.handleChangeTab('subscriptions');
      } else if (action === 'rollback_network') {
        ctrl.handleRollbackNetwork();
      }
    },
    [
      ctrl.handleChangeProxyMode,
      ctrl.handleChangeTab,
      ctrl.handleRollbackNetwork,
      ctrl.handleStartProxy,
    ],
  );

  useEffect(() => {
    void ctrl.activeTab;
    window.scrollTo({ top: 0, behavior: 'instant' });
    document.documentElement.scrollTop = 0;
    document.body.scrollTop = 0;
    const shellBody = document.querySelector<HTMLElement>('[data-pochita="app-shell-body"]');
    if (shellBody) shellBody.scrollTop = 0;
  }, [ctrl.activeTab]);

  return (
    <Tabs
      value={ctrl.activeTab}
      onValueChange={ctrl.handleChangeTab}
      tabOrder={MANAGER_TAB_ORDER}
      className="h-dvh min-h-0"
    >
      <AppShell
        variant="page"
        viewportMode="fill"
        fullBleed
        headerMode="compact"
        title="代理管理"
        className="proxy-manager-shell min-h-0 flex-1"
        bodyClassName="gap-2.5 py-2.5"
        headerLeading={
          <div className="flex size-7 items-center justify-center rounded-[var(--radius-control)] bg-[var(--accent-soft)] text-[var(--accent)]">
            <Globe className="size-3.5" />
          </div>
        }
        headerTrailing={
          <Badge variant={ctrl.daemonOnline ? 'success' : 'danger'} dot className="shrink-0">
            {isPreview ? '预览模式' : ctrl.daemonOnline ? '服务就绪' : '服务离线'}
          </Badge>
        }
        bottomSlot={<ManagerBottomNav />}
      >
        {showOfflineBanner ? (
          <StatusBanner
            tone="danger"
            title="代理服务未运行"
            description="无法连接到 SideVeil 代理后台服务，点击右侧按钮可立即拉起服务。"
            action={
              <div className="flex items-center gap-1.5">
                <Button
                  size="sm"
                  variant="secondary"
                  aria-label="重新检测代理服务状态"
                  onClick={() => void ctrl.refreshAll(true)}
                >
                  <RefreshCw className="size-3.5" />
                </Button>
                <Button
                  size="sm"
                  variant="primary"
                  disabled={ctrl.startingDaemon}
                  aria-label="立即启动代理后台服务"
                  onClick={() => void ctrl.handleStartDaemon()}
                >
                  <Play className="size-3.5" />
                  <span>{ctrl.startingDaemon ? '启动中...' : '启动代理服务'}</span>
                </Button>
              </div>
            }
          />
        ) : null}

        <ProxyManagerTabs
          ctrl={ctrl}
          visitedTabs={visitedTabs}
          diagnosticsContext={diagnosticsContext}
          onGoToSubscriptions={handleGoToSubscriptions}
          onDiagnosticAction={handleDiagnosticAction}
        />
      </AppShell>
    </Tabs>
  );
}

/**
 * Root KernelSU Manager WebUI component mounting theme, toast, and KSU-aware bridge providers.
 */
export function ProxyManagerApp() {
  const bridgeOptions = useMemo(() => createProxyBridgeOptions('manager'), []);

  return (
    <ThemeProvider
      defaultTheme="coloros-glass"
      defaultColorMode="system"
      defaultSurfaceMode="standalone"
      syncEnabled={true}
    >
      <ToastProvider>
        <SideVeilPluginProvider manifest={PROXY_PLUGIN_MANIFEST} bridgeOptions={bridgeOptions}>
          <ProxyManagerWorkbench />
        </SideVeilPluginProvider>
      </ToastProvider>
    </ThemeProvider>
  );
}

export default ProxyManagerApp;
