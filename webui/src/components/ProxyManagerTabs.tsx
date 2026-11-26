/**
 * Swipeable 4-tab panel container for KernelSU Manager WebUI, lazily loading non-initial tabs
 * (`activity`, `subscriptions`, `settings`) only when first visited.
 */

import { Card, TabsContent } from '@gojona/ui';
import { lazy, Suspense } from 'react';
import type { DiagnosticQuickAction, DiagnosticsContext } from '../diagnosticsHelpers.ts';
import type { ProxyTabId } from '../types.ts';
import type { useProxyController } from '../useProxyController.ts';
import { NodesTab } from './NodesTab.tsx';
import { StatusBarCard } from './StatusBarCard.tsx';

const ActivityTab = lazy(() =>
  import('./ActivityTab.tsx').then((m) => ({ default: m.ActivityTab })),
);
const SubscriptionsTab = lazy(() =>
  import('./SubscriptionsTab.tsx').then((m) => ({ default: m.SubscriptionsTab })),
);
const SettingsTab = lazy(() =>
  import('./SettingsTab.tsx').then((m) => ({ default: m.SettingsTab })),
);

function TabPanelFallback() {
  return (
    <Card className="flex items-center justify-center p-6 text-xs text-[var(--text-secondary)]">
      正在加载页面...
    </Card>
  );
}

/** Props for {@link ProxyManagerTabs}. */
export interface ProxyManagerTabsProps {
  ctrl: ReturnType<typeof useProxyController>;
  visitedTabs: ReadonlySet<ProxyTabId>;
  diagnosticsContext: DiagnosticsContext;
  onGoToSubscriptions: () => void;
  onDiagnosticAction: (action: DiagnosticQuickAction) => void;
}

/**
 * Renders all four `<TabsContent>` panels inside `<AppShell>` so 1:1 swipe gestures
 * remain active across tabs while deferring non-first-screen tab bundles until visited.
 */
export function ProxyManagerTabs({
  ctrl,
  visitedTabs,
  diagnosticsContext,
  onGoToSubscriptions,
  onDiagnosticAction,
}: ProxyManagerTabsProps) {
  return (
    <>
      <TabsContent value="nodes">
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
            onGoToSubscriptions={onGoToSubscriptions}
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
      </TabsContent>

      <TabsContent value="activity">
        {visitedTabs.has('activity') ? (
          <Suspense fallback={<TabPanelFallback />}>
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
              onDiagnosticAction={onDiagnosticAction}
              onChangeConnectionSearch={ctrl.setConnectionSearch}
              onRefreshConnections={ctrl.handleRefreshConnections}
              onCloseConnections={ctrl.handleCloseConnections}
            />
          </Suspense>
        ) : null}
      </TabsContent>

      <TabsContent value="subscriptions">
        {visitedTabs.has('subscriptions') ? (
          <Suspense fallback={<TabPanelFallback />}>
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
          </Suspense>
        ) : null}
      </TabsContent>

      <TabsContent value="settings">
        {visitedTabs.has('settings') ? (
          <Suspense fallback={<TabPanelFallback />}>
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
          </Suspense>
        ) : null}
      </TabsContent>
    </>
  );
}
