/**
 * Fixed 4-tab mobile bottom navigation bar for KernelSU Manager WebUI (`节点` / `测试` / `订阅` / `设置`)
 * with safe-area bottom inset clearance and generous touch targets.
 */

import { cn } from '@gojona/ui';
import { Activity, Network, Rss, Settings2 } from 'lucide-react';
import type { ComponentType } from 'react';
import type { ProxyTabId } from '../types.ts';

interface NavTabItem {
  id: ProxyTabId;
  label: string;
  ariaLabel: string;
  Icon: ComponentType<{ className?: string }>;
}

const MANAGER_NAV_ITEMS: readonly NavTabItem[] = [
  { id: 'nodes', label: '节点', ariaLabel: '切换到节点页', Icon: Network },
  { id: 'activity', label: '测试', ariaLabel: '切换到网络连接测试页', Icon: Activity },
  { id: 'subscriptions', label: '订阅', ariaLabel: '切换到订阅管理页', Icon: Rss },
  { id: 'settings', label: '设置', ariaLabel: '切换到内核与高级设置页', Icon: Settings2 },
];

/** Props for {@link ManagerBottomNav}. */
export interface ManagerBottomNavProps {
  activeTab: ProxyTabId;
  onChangeTab: (tab: ProxyTabId) => void;
}

/**
 * Renders the sticky bottom tab bar anchored to the bottom of the mobile viewport.
 */
export function ManagerBottomNav({ activeTab, onChangeTab }: ManagerBottomNavProps) {
  return (
    <nav
      aria-label="主导航栏"
      className="fixed inset-x-0 bottom-0 z-30 border-t border-[var(--border-hairline)] bg-[color-mix(in_oklab,var(--surface-card)_92%,transparent)] backdrop-blur-md pb-[env(safe-area-inset-bottom)]"
    >
      <div className="mx-auto grid max-w-2xl grid-cols-4">
        {MANAGER_NAV_ITEMS.map(({ id, label, ariaLabel, Icon }) => {
          const active = activeTab === id;
          return (
            <button
              key={id}
              type="button"
              aria-current={active ? 'page' : undefined}
              aria-label={ariaLabel}
              onClick={() => onChangeTab(id)}
              className={cn(
                'flex min-h-[56px] cursor-pointer flex-col items-center justify-center gap-1 px-2 py-2 text-[11px] font-medium transition-colors duration-150 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--accent)]',
                active
                  ? 'text-[var(--accent)]'
                  : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]',
              )}
            >
              <span
                className={cn(
                  'flex h-7 w-12 items-center justify-center rounded-full transition-colors duration-150',
                  active && 'bg-[var(--accent-soft)]',
                )}
              >
                <Icon className="size-4" />
              </span>
              <span>{label}</span>
            </button>
          );
        })}
      </div>
    </nav>
  );
}
