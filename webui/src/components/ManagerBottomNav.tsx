/**
 * Docked 4-tab bottom module selector for KernelSU Manager WebUI (`节点` / `测试` / `订阅` / `设置`)
 * built on `@gojona/ui` `<BottomNav>` and `<TabsTrigger>` with 1:1 swipe indicator sync.
 */

import { BottomNav, TabsTrigger } from '@gojona/ui';
import { Activity, Network, Rss, Settings2 } from 'lucide-react';
import type { ComponentType } from 'react';
import type { ProxyTabId } from '../types.ts';

interface NavTabItem {
  id: ProxyTabId;
  label: string;
  ariaLabel: string;
  Icon: ComponentType<{ className?: string }>;
}

/** Explicit horizontal swipe order for KernelSU Manager bottom navigation tabs. */
export const MANAGER_TAB_ORDER: readonly ProxyTabId[] = [
  'nodes',
  'activity',
  'subscriptions',
  'settings',
];

const MANAGER_NAV_ITEMS: readonly NavTabItem[] = [
  { id: 'nodes', label: '节点', ariaLabel: '切换到节点页', Icon: Network },
  { id: 'activity', label: '测试', ariaLabel: '切换到网络连接测试页', Icon: Activity },
  { id: 'subscriptions', label: '订阅', ariaLabel: '切换到订阅管理页', Icon: Rss },
  { id: 'settings', label: '设置', ariaLabel: '切换到内核与高级设置页', Icon: Settings2 },
];

/**
 * Renders the full-width bottom module dock inside `<AppShell bottomSlot={...}>`.
 */
export function ManagerBottomNav() {
  return (
    <BottomNav aria-label="主导航栏">
      {MANAGER_NAV_ITEMS.map(({ id, label, ariaLabel, Icon }) => (
        <TabsTrigger key={id} value={id} icon={<Icon className="size-4" />} aria-label={ariaLabel}>
          {label}
        </TabsTrigger>
      ))}
    </BottomNav>
  );
}
