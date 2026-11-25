/**
 * Lifecycle synchronization hook wiring backend connectivity, drawer visibility resumes,
 * `plugin.eventLagged` recovery, and daemon `statusChanged` / `groupsUpdated` push events.
 */

import {
  type PluginBackendState,
  usePanelVisibility,
  usePluginEventLagged,
} from '@gojona/sideveil-sdk';
import { type RefObject, useEffect, useRef } from 'react';
import {
  type NodesListResponse,
  PROXY_EVENTS,
  type ProxyGroupView,
  type ProxySettingsResponse,
  type ProxyStatusResponse,
} from './types.ts';
import { useTypedProxyEvent } from './useProxyRpc.ts';

export interface ProxySyncEffectsDeps {
  mountedRef: RefObject<boolean>;
  isNativeHost: boolean;
  backendState: PluginBackendState;
  backendOnline: boolean;
  statusRef: RefObject<ProxyStatusResponse>;
  nodesLiveRef: RefObject<boolean>;
  groupsEpochRef: RefObject<number>;
  commitStatus: (next: ProxyStatusResponse) => void;
  setNodesLive: (live: boolean) => void;
  applyNodesList: (res: NodesListResponse | null | undefined, subId?: string | null) => void;
  selectGlobalGroupIfPresent: (groups?: readonly ProxyGroupView[]) => void;
  applySettings: (next: ProxySettingsResponse | null | undefined) => void;
  listNodes: () => Promise<NodesListResponse>;
  getSettings: () => Promise<ProxySettingsResponse>;
  refreshAll: (silent?: boolean) => Promise<void>;
}

/**
 * Keeps controller state coherent across background/foreground drawer transitions,
 * dropped event notifications, and asynchronous daemon push events.
 */
export function useProxySyncEffects({
  mountedRef,
  isNativeHost,
  backendState,
  backendOnline,
  statusRef,
  nodesLiveRef,
  groupsEpochRef,
  commitStatus,
  setNodesLive,
  applyNodesList,
  selectGlobalGroupIfPresent,
  applySettings,
  listNodes,
  getSettings,
  refreshAll,
}: ProxySyncEffectsDeps) {
  const { visible } = usePanelVisibility();
  const prevVisibleRef = useRef(visible);

  useEffect(() => {
    if (isNativeHost && backendState === 'offline') return;
    void refreshAll(true);
  }, [backendState, isNativeHost, refreshAll]);

  useEffect(() => {
    const wasVisible = prevVisibleRef.current;
    prevVisibleRef.current = visible;
    if (!wasVisible && visible && backendOnline) {
      void refreshAll(true);
    }
  }, [backendOnline, refreshAll, visible]);

  usePluginEventLagged(() => {
    if (mountedRef.current && backendOnline) {
      void refreshAll(true);
    }
  });

  useTypedProxyEvent(PROXY_EVENTS.STATUS_CHANGED, (payload) => {
    if (!mountedRef.current || !payload || typeof payload !== 'object') return;
    const prevRunning = statusRef.current.running;
    const prevMode = statusRef.current.proxyMode;
    commitStatus(payload);

    if (!payload.running) {
      setNodesLive(false);
    } else if (!prevRunning || !nodesLiveRef.current || payload.proxyMode !== prevMode) {
      void listNodes()
        .then((nodesRes) => {
          if (!mountedRef.current || !nodesRes) return;
          applyNodesList(nodesRes, payload.activeSubscriptionId);
          if (payload.proxyMode === 'global') {
            selectGlobalGroupIfPresent(nodesRes.groups);
          }
        })
        .catch(() => {});
    }

    if (payload.proxyMode === 'global') {
      selectGlobalGroupIfPresent();
    }

    if (prevRunning !== payload.running) {
      void getSettings()
        .then((settingsRes) => {
          if (mountedRef.current) applySettings(settingsRes);
        })
        .catch(() => {});
    }
  });

  useTypedProxyEvent(PROXY_EVENTS.GROUPS_UPDATED, (payload) => {
    if (!mountedRef.current) return;
    groupsEpochRef.current += 1;
    applyNodesList(payload);
    if (statusRef.current.proxyMode === 'global') {
      selectGlobalGroupIfPresent(payload?.groups);
    }
  });
}
