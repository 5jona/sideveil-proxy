import { usePluginRpc } from '@pochita/sideveil-sdk';
import { useMemo } from 'react';
import {
  type NodesListResponse,
  type ProxyStatusResponse,
  RPC_METHODS,
  type SelectNodeParams,
  type SelectNodeResponse,
  type SetAutoUpdateParams,
  type SetEnabledParams,
  type SetModeParams,
  type SetRoutingModeParams,
  type SubscriptionIdParams,
  type SubscriptionImportParams,
  type SubscriptionImportResponse,
  type SubscriptionListResponse,
  type SubscriptionRefreshResponse,
  type TestDelayParams,
  type TestDelayResponse,
  type TestGroupDelayParams,
  type TestGroupDelayResponse,
} from './types.ts';

const LONG_RPC_OPTIONS = { timeoutMs: 25_000 } as const;

/**
 * Typed JSON-RPC method invokers for the SideVeil Proxy plugin backend.
 * Long-running lifecycle, subscription fetch, and group latency operations use a 25s timeout.
 */
export function useProxyRpc() {
  const { invoke: getStatus } = usePluginRpc<undefined, ProxyStatusResponse>(
    RPC_METHODS.PROXY_GET_STATUS,
  );
  const { invoke: setEnabled } = usePluginRpc<SetEnabledParams, ProxyStatusResponse>(
    RPC_METHODS.PROXY_SET_ENABLED,
    LONG_RPC_OPTIONS,
  );
  const { invoke: setMode } = usePluginRpc<SetModeParams, ProxyStatusResponse>(
    RPC_METHODS.PROXY_SET_MODE,
  );
  const { invoke: setRoutingMode } = usePluginRpc<SetRoutingModeParams, ProxyStatusResponse>(
    RPC_METHODS.PROXY_SET_ROUTING_MODE,
    LONG_RPC_OPTIONS,
  );
  const { invoke: setAutoUpdate } = usePluginRpc<SetAutoUpdateParams, ProxyStatusResponse>(
    RPC_METHODS.PROXY_SET_AUTO_UPDATE,
  );
  const { invoke: rollbackNetwork } = usePluginRpc<undefined, ProxyStatusResponse>(
    RPC_METHODS.PROXY_ROLLBACK_NETWORK,
  );
  const { invoke: listSubscriptions } = usePluginRpc<undefined, SubscriptionListResponse>(
    RPC_METHODS.SUBSCRIPTION_LIST,
  );
  const { invoke: importSubscription } = usePluginRpc<
    SubscriptionImportParams,
    SubscriptionImportResponse
  >(RPC_METHODS.SUBSCRIPTION_IMPORT, LONG_RPC_OPTIONS);
  const { invoke: refreshSubscription } = usePluginRpc<
    SubscriptionIdParams,
    SubscriptionRefreshResponse
  >(RPC_METHODS.SUBSCRIPTION_REFRESH, LONG_RPC_OPTIONS);
  const { invoke: selectSubscription } = usePluginRpc<SubscriptionIdParams, ProxyStatusResponse>(
    RPC_METHODS.SUBSCRIPTION_SELECT,
    LONG_RPC_OPTIONS,
  );
  const { invoke: deleteSubscription } = usePluginRpc<
    SubscriptionIdParams,
    SubscriptionListResponse
  >(RPC_METHODS.SUBSCRIPTION_DELETE);
  const { invoke: listNodes } = usePluginRpc<undefined, NodesListResponse>(RPC_METHODS.NODES_LIST);
  const { invoke: selectNode } = usePluginRpc<SelectNodeParams, SelectNodeResponse>(
    RPC_METHODS.NODES_SELECT,
  );
  const { invoke: testDelay } = usePluginRpc<TestDelayParams, TestDelayResponse>(
    RPC_METHODS.NODES_TEST_DELAY,
  );
  const { invoke: testGroupDelay } = usePluginRpc<TestGroupDelayParams, TestGroupDelayResponse>(
    RPC_METHODS.NODES_TEST_GROUP_DELAY,
    LONG_RPC_OPTIONS,
  );

  return useMemo(
    () => ({
      getStatus,
      setEnabled,
      setMode,
      setRoutingMode,
      setAutoUpdate,
      rollbackNetwork,
      listSubscriptions,
      importSubscription,
      refreshSubscription,
      selectSubscription,
      deleteSubscription,
      listNodes,
      selectNode,
      testDelay,
      testGroupDelay,
    }),
    [
      deleteSubscription,
      getStatus,
      importSubscription,
      listNodes,
      listSubscriptions,
      refreshSubscription,
      rollbackNetwork,
      selectNode,
      selectSubscription,
      setAutoUpdate,
      setEnabled,
      setMode,
      setRoutingMode,
      testDelay,
      testGroupDelay,
    ],
  );
}
