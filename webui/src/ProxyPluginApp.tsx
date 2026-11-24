/**
 * SideVeil Proxy drawer application shell providing theme synchronization, toast notifications,
 * bridge transport, and 4-tab navigation (`nodes`, `activity`, `subscriptions`, `settings`).
 */

import type { BridgeOptions } from '@gojona/bridge';
import {
  resolvePluginOrigin,
  SideVeilPluginProvider,
  useContainerAction,
  usePluginBackendState,
} from '@gojona/sideveil-sdk';
import {
  AppShell,
  Badge,
  Button,
  cn,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  ThemeProvider,
  ToastProvider,
} from '@gojona/ui';
import { Activity, Globe, Network, Rss, Settings2, X } from 'lucide-react';
import { useMemo } from 'react';
import { ActivityTab } from './components/ActivityTab.tsx';
import { NodesTab } from './components/NodesTab.tsx';
import { SettingsTab } from './components/SettingsTab.tsx';
import { StatusBarCard } from './components/StatusBarCard.tsx';
import { SubscriptionsTab } from './components/SubscriptionsTab.tsx';
import { PROXY_PLUGIN_MANIFEST } from './manifest.ts';
import { createMockProxyHandlers } from './mockProxyBridge.ts';
import { useProxyController } from './useProxyController.ts';
import { useSyncedTheme } from './useSyncedTheme.ts';

const PROXY_TAB_ORDER = ['nodes', 'activity', 'subscriptions', 'settings'] as const;

function ProxyWorkbench() {
  const { isNativeHost } = useSyncedTheme();
  const { dismiss } = useContainerAction();
  const backendState = usePluginBackendState();
  const ctrl = useProxyController(isNativeHost, backendState);
  const backendOnline = !isNativeHost || backendState === 'online';

  return (
    <div
      className={cn(
        'flex w-full flex-col',
        isNativeHost ? 'h-dvh overflow-hidden' : 'mx-auto min-h-dvh max-w-[344px] p-2',
      )}
    >
      <AppShell
        variant="drawer"
        title="代理控制"
        bodyClassName="flex flex-col"
        className={
          isNativeHost
            ? 'h-full min-h-0 flex-1'
            : 'min-h-[calc(100dvh-1rem)] flex-1 rounded-[var(--radius-panel)]'
        }
        headerLeading={
          <div className="flex size-7 items-center justify-center rounded-[var(--radius-control)] bg-[var(--accent-soft)] text-[var(--accent)]">
            <Globe className="size-3.5" />
          </div>
        }
        headerTrailing={
          <div className="flex items-center gap-1.5">
            <Badge variant={backendOnline ? 'success' : 'neutral'} dot>
              {!isNativeHost ? '预览' : backendState === 'online' ? '守护就绪' : '守护离线'}
            </Badge>
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label="关闭代理控制抽屉"
              onClick={() => void dismiss()}
            >
              <X className="size-4" />
            </Button>
          </div>
        }
      >
        <div className="flex w-full grow shrink-0 flex-col gap-2.5">
          <div className="shrink-0">
            <StatusBarCard
              status={ctrl.status}
              activeSubscriptionName={ctrl.activeSubscriptionName}
              hasSubscription={ctrl.hasSubscription}
              busy={ctrl.busy}
              traffic={ctrl.traffic}
              closingConnections={ctrl.closingConnections}
              foregroundPackage={ctrl.foregroundPackage}
              appRouting={ctrl.settings.appRouting}
              savingAppRouting={ctrl.savingAppRouting}
              onToggleEnabled={ctrl.handleToggleEnabled}
              onChangeProxyMode={ctrl.handleChangeProxyMode}
              onCloseConnections={ctrl.handleCloseConnections}
              onToggleAppPackage={ctrl.handleToggleAppPackage}
            />
          </div>

          <Tabs
            className="flex flex-1 shrink-0 flex-col"
            value={ctrl.activeTab}
            onValueChange={ctrl.handleChangeTab}
            tabOrder={PROXY_TAB_ORDER}
          >
            <TabsList className="shrink-0" aria-label="代理控制功能页签">
              <TabsTrigger value="nodes" className="gap-1 px-2">
                <Network className="size-3.5" />
                <span>节点</span>
              </TabsTrigger>
              <TabsTrigger value="activity" className="gap-1 px-2">
                <Activity className="size-3.5" />
                <span>连接</span>
              </TabsTrigger>
              <TabsTrigger value="subscriptions" className="gap-1 px-2">
                <Rss className="size-3.5" />
                <span>订阅</span>
              </TabsTrigger>
              <TabsTrigger value="settings" className="gap-1 px-2">
                <Settings2 className="size-3.5" />
                <span>设置</span>
              </TabsTrigger>
            </TabsList>

            <TabsContent value="nodes" className="mt-2.5 flex-1 shrink-0">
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
                onGoToImport={ctrl.handleGoToImport}
                onStartProxy={ctrl.handleStartProxy}
              />
            </TabsContent>

            <TabsContent value="activity" className="mt-2.5 flex-1 shrink-0">
              <ActivityTab
                running={ctrl.status.running}
                diagnostics={ctrl.diagnostics}
                runningDiagnostics={ctrl.runningDiagnostics}
                connections={ctrl.connections}
                connectionsLoading={ctrl.connectionsLoading}
                connectionSearch={ctrl.connectionSearch}
                closingConnections={ctrl.closingConnections}
                onRunDiagnostics={ctrl.handleRunDiagnostics}
                onChangeConnectionSearch={ctrl.setConnectionSearch}
                onRefreshConnections={ctrl.handleRefreshConnections}
                onCloseConnections={ctrl.handleCloseConnections}
              />
            </TabsContent>

            <TabsContent value="subscriptions" className="mt-2.5 flex-1 shrink-0">
              <SubscriptionsTab
                subscriptions={ctrl.subscriptions}
                activeId={ctrl.status.activeSubscriptionId ?? null}
                autoUpdateHours={ctrl.status.autoUpdateHours}
                refreshingId={ctrl.refreshingSubId}
                updatingId={ctrl.updatingSubId}
                importing={ctrl.importingSub}
                openImportSignal={ctrl.openImportSignal}
                onImportSubscription={ctrl.handleImportSubscription}
                onUpdateSubscription={ctrl.handleUpdateSubscription}
                onSelectSubscription={ctrl.handleSelectSubscription}
                onRefreshSubscription={ctrl.handleRefreshSubscription}
                onDeleteSubscription={ctrl.handleDeleteSubscription}
                onChangeAutoUpdate={ctrl.handleChangeAutoUpdate}
              />
            </TabsContent>

            <TabsContent value="settings" className="mt-2.5 flex-1 shrink-0">
              <SettingsTab
                status={ctrl.status}
                settings={ctrl.settings}
                busy={ctrl.busy}
                savingAdvanced={ctrl.savingAdvanced}
                savingSmartToggle={ctrl.savingSmartToggle}
                savingAppRouting={ctrl.savingAppRouting}
                evaluatingSmart={ctrl.evaluatingSmart}
                onChangeRoutingMode={ctrl.handleChangeRoutingMode}
                onUpdateAdvancedConfig={ctrl.handleUpdateAdvancedConfig}
                onUpdateSmartToggle={ctrl.handleUpdateSmartToggle}
                onEvaluateSmartToggle={ctrl.handleEvaluateSmartToggle}
                onSetAppRouting={ctrl.handleSetAppRouting}
                onRollbackNetwork={ctrl.handleRollbackNetwork}
              />
            </TabsContent>
          </Tabs>
        </div>
      </AppShell>
    </div>
  );
}

/**
 * Root SideVeil Proxy plugin component mounting the theme, toast, and plugin bridge providers.
 */
export function ProxyPluginApp() {
  const bridgeOptions = useMemo<BridgeOptions>(() => {
    const mocks = createMockProxyHandlers();
    return {
      allowUrlOverride: false,
      allowedOrigins: [resolvePluginOrigin(PROXY_PLUGIN_MANIFEST.id)],
      mockNamespace: 'sideveil-proxy',
      onMockRpc: mocks.onMockRpc,
      onMockPluginInvoke: mocks.onMockPluginInvoke,
    };
  }, []);

  return (
    <ThemeProvider
      defaultTheme="coloros-glass"
      defaultColorMode="system"
      defaultSurfaceMode="native-glass"
      syncEnabled={false}
    >
      <ToastProvider>
        <SideVeilPluginProvider manifest={PROXY_PLUGIN_MANIFEST} bridgeOptions={bridgeOptions}>
          <ProxyWorkbench />
        </SideVeilPluginProvider>
      </ToastProvider>
    </ThemeProvider>
  );
}

export default ProxyPluginApp;
