/**
 * Full-featured KernelSU Manager WebUI (`out/stage/webroot/`) providing 4-tab mobile navigation
 * across Nodes, Connection Test Center, Subscriptions, and Mihomo Core & Network Settings.
 */

import { SideVeilPluginProvider, usePluginBackendState } from '@gojona/sideveil-sdk';
import { AppShell, Badge, Button, StatusBanner, ThemeProvider, ToastProvider } from '@gojona/ui';
import { Globe, Play, RefreshCw } from 'lucide-react';
import { useCallback, useEffect, useMemo } from 'react';
import { ActivityTab } from './components/ActivityTab.tsx';
import { ManagerBottomNav } from './components/ManagerBottomNav.tsx';
import { NodesTab } from './components/NodesTab.tsx';
import { SettingsTab } from './components/SettingsTab.tsx';
import { StatusBarCard } from './components/StatusBarCard.tsx';
import { SubscriptionsTab } from './components/SubscriptionsTab.tsx';
import type { DiagnosticQuickAction, DiagnosticsContext } from './diagnosticsHelpers.ts';
import { createProxyBridgeOptions } from './ksuBridge.ts';
import { PROXY_PLUGIN_MANIFEST } from './manifest.ts';
import { useProxyController } from './useProxyController.ts';

function ProxyManagerWorkbench() {
  const backendState = usePluginBackendState();
  const ctrl = useProxyController({
    surface: 'manager',
    isNativeHost: false,
    backendState,
  });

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
    [ctrl],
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
    <div className="min-h-dvh w-full">
      <AppShell
        variant="page"
        headerMode="compact"
        title="代理管理"
        className="proxy-manager-shell"
        maxWidthClassName="max-w-2xl"
        bodyClassName="gap-2.5 px-3 py-2.5 pb-24"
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

        {ctrl.activeTab === 'nodes' ? (
          <div className="flex flex-col gap-3">
            <StatusBarCard
              status={ctrl.status}
              activeSubscriptionName={ctrl.activeSubscriptionName}
              subscriptionAlert={ctrl.subscriptionAlert}
              hasSubscription={ctrl.hasSubscription}
              busy={ctrl.busy}
              showCoreVersion
              traffic={ctrl.traffic}
              closingConnections={ctrl.closingConnections}
              onToggleEnabled={ctrl.handleToggleEnabled}
              onChangeProxyMode={ctrl.handleChangeProxyMode}
              onOpenDiagnostics={ctrl.handleOpenDiagnostics}
              onGoToSubscriptions={() => ctrl.handleChangeTab('subscriptions')}
              onCloseConnections={ctrl.handleCloseConnections}
            />
            <NodesTab
              groups={ctrl.groups}
              hasSubscription={ctrl.hasSubscription}
              running={ctrl.status.running}
              live={ctrl.nodesLive}
              proxyMode={ctrl.status.proxyMode}
              busy={ctrl.busy}
              selectedGroupName={ctrl.selectedGroupName}
              sortByDelay={ctrl.sortByDelay}
              onToggleSortByDelay={ctrl.handleToggleSortByDelay}
              testingNode={ctrl.testingNode}
              testingNodes={ctrl.testingNodes}
              testingGroup={ctrl.testingGroup}
              onSelectGroup={ctrl.handleSelectGroup}
              onSelectNode={ctrl.handleSelectNode}
              onTestNodeDelay={ctrl.handleTestNodeDelay}
              onTestGroupDelay={ctrl.handleTestGroupDelay}
              onChangeProxyMode={ctrl.handleChangeProxyMode}
              onGoToImport={ctrl.handleGoToImport}
              onStartProxy={ctrl.handleStartProxy}
            />
          </div>
        ) : null}

        {ctrl.activeTab === 'activity' ? (
          <ActivityTab
            running={ctrl.status.running}
            diagnostics={ctrl.diagnostics}
            runningDiagnostics={ctrl.runningDiagnostics}
            connectivity={ctrl.connectivity}
            testingConnectivity={ctrl.testingConnectivity}
            egressIp={ctrl.egressIp}
            checkingEgressIp={ctrl.checkingEgressIp}
            runningFullTest={ctrl.runningFullTest}
            diagnosticsContext={diagnosticsContext}
            connections={ctrl.connections}
            connectionsLoading={ctrl.connectionsLoading}
            connectionSearch={ctrl.connectionSearch}
            closingConnections={ctrl.closingConnections}
            onRunFullTest={ctrl.handleRunFullTest}
            onTestConnectivity={ctrl.handleTestConnectivity}
            onCheckEgressIp={ctrl.handleCheckEgressIp}
            onRunDiagnostics={ctrl.handleRunDiagnostics}
            onDiagnosticAction={handleDiagnosticAction}
            onChangeConnectionSearch={ctrl.setConnectionSearch}
            onRefreshConnections={ctrl.handleRefreshConnections}
            onCloseConnections={ctrl.handleCloseConnections}
          />
        ) : null}

        {ctrl.activeTab === 'subscriptions' ? (
          <SubscriptionsTab
            subscriptions={ctrl.subscriptions}
            activeId={ctrl.status.activeSubscriptionId ?? null}
            autoUpdateHours={ctrl.status.autoUpdateHours}
            refreshingId={ctrl.refreshingSubId}
            updatingId={ctrl.updatingSubId}
            selectingId={ctrl.selectingSubId}
            deletingId={ctrl.deletingSubId}
            importing={ctrl.importingSub}
            openImportSignal={ctrl.openImportSignal}
            onImportSubscription={ctrl.handleImportSubscription}
            onUpdateSubscription={ctrl.handleUpdateSubscription}
            onSelectSubscription={ctrl.handleSelectSubscription}
            onRefreshSubscription={ctrl.handleRefreshSubscription}
            onDeleteSubscription={ctrl.handleDeleteSubscription}
            onChangeAutoUpdate={ctrl.handleChangeAutoUpdate}
          />
        ) : null}

        {ctrl.activeTab === 'settings' ? (
          <SettingsTab
            status={ctrl.status}
            settings={ctrl.settings}
            coreUpdateStatus={ctrl.coreUpdateStatus}
            checkingCoreUpdate={ctrl.checkingCoreUpdate}
            startingCoreUpdate={ctrl.startingCoreUpdate}
            rollingBackCore={ctrl.rollingBackCore}
            restoringCore={ctrl.restoringCore}
            foregroundPackage={ctrl.foregroundPackage}
            busy={ctrl.busy}
            savingAdvanced={ctrl.savingAdvanced}
            savingAppRouting={ctrl.savingAppRouting}
            onCheckCoreUpdate={ctrl.handleCheckCoreUpdate}
            onStartCoreUpdate={ctrl.handleStartCoreUpdate}
            onRollbackCore={ctrl.handleRollbackCore}
            onRestoreBundledCore={ctrl.handleRestoreBundledCore}
            onUpdateAdvancedConfig={ctrl.handleUpdateAdvancedConfig}
            onSetAppRouting={ctrl.handleSetAppRouting}
            onRollbackNetwork={ctrl.handleRollbackNetwork}
          />
        ) : null}
      </AppShell>

      <ManagerBottomNav activeTab={ctrl.activeTab} onChangeTab={ctrl.handleChangeTab} />
    </div>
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
