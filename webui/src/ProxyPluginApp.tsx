/**
 * SideVeil Proxy lightweight drawer application shell (`out/stage/plugin/web/`).
 * Focuses strictly on fast on-the-go controls: master proxy switch, live speed, mode toggle,
 * foreground app split-tunnel toggle, and strategy group / node quick switching.
 */

import {
  SideVeilPluginProvider,
  useContainerAction,
  usePluginBackendState,
} from '@gojona/sideveil-sdk';
import { AppShell, Badge, Button, cn, ThemeProvider, ToastProvider } from '@gojona/ui';
import { Globe, X } from 'lucide-react';
import { useMemo } from 'react';
import { NodesTab } from './components/NodesTab.tsx';
import { StatusBarCard } from './components/StatusBarCard.tsx';
import { createProxyBridgeOptions } from './ksuBridge.ts';
import { PROXY_PLUGIN_MANIFEST } from './manifest.ts';
import { useProxyController } from './useProxyController.ts';
import { useSyncedTheme } from './useSyncedTheme.ts';

function ProxyDrawerWorkbench() {
  const { isNativeHost } = useSyncedTheme();
  const { dismiss } = useContainerAction();
  const backendState = usePluginBackendState();
  const ctrl = useProxyController({
    surface: 'drawer',
    isNativeHost,
    backendState,
  });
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
        headerMode="compact"
        fullBleed
        title="代理控制"
        bodyClassName="flex flex-col px-2.5 py-2"
        className={
          isNativeHost
            ? 'h-full min-h-0 flex-1'
            : 'min-h-[calc(100dvh-1rem)] flex-1 rounded-[var(--radius-panel)]'
        }
        headerLeading={
          <div className="flex size-6 items-center justify-center rounded-[var(--radius-control)] bg-[var(--accent-soft)] text-[var(--accent)]">
            <Globe className="size-3.5" />
          </div>
        }
        headerTrailing={
          <div className="flex items-center gap-1.5">
            <Badge variant={backendOnline ? 'success' : 'neutral'} dot>
              {!isNativeHost ? '预览' : backendState === 'online' ? '服务就绪' : '服务离线'}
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
        footer={
          <p className="text-center text-[10px] leading-snug text-[var(--text-secondary)]">
            订阅管理、连接测试与内核更新请在 KernelSU 管理器中打开
          </p>
        }
      >
        <div className="flex w-full grow shrink-0 flex-col gap-2">
          <div className="shrink-0">
            <StatusBarCard
              compact
              status={ctrl.status}
              activeSubscriptionName={ctrl.activeSubscriptionName}
              subscriptionAlert={ctrl.subscriptionAlert}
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

          <div className="flex-1 shrink-0">
            <NodesTab
              compact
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
              onStartProxy={ctrl.handleStartProxy}
            />
          </div>
        </div>
      </AppShell>
    </div>
  );
}

/**
 * Root SideVeil Proxy drawer plugin component mounting theme, toast, and plugin bridge providers.
 */
export function ProxyPluginApp() {
  const bridgeOptions = useMemo(() => createProxyBridgeOptions('drawer'), []);

  return (
    <ThemeProvider
      defaultTheme="frosted-glass"
      defaultColorMode="system"
      defaultSurfaceMode="native-glass"
      syncEnabled={false}
    >
      <ToastProvider>
        <SideVeilPluginProvider manifest={PROXY_PLUGIN_MANIFEST} bridgeOptions={bridgeOptions}>
          <ProxyDrawerWorkbench />
        </SideVeilPluginProvider>
      </ToastProvider>
    </ThemeProvider>
  );
}

export default ProxyPluginApp;
