import { usePluginEvent, usePluginRpc } from '@pochita/sideveil-sdk';
import { useMemo } from 'react';
import {
  PROXY_METHODS,
  type ProxyEventPayloadMap,
  type ProxyRpcMethodMap,
} from './generated/proxyContract.ts';

/**
 * Typed plugin push-event subscription bound to generated {@link ProxyEventPayloadMap}.
 */
export function useTypedProxyEvent<E extends keyof ProxyEventPayloadMap>(
  event: E,
  handler: (payload: ProxyEventPayloadMap[E]) => void,
) {
  usePluginEvent<ProxyEventPayloadMap[E]>(event, handler);
}

const LONG_RPC_OPTIONS = { timeoutMs: 25_000 } as const;

type ProxyRpcMethod = keyof ProxyRpcMethodMap;
type ProxyRpcParams<M extends ProxyRpcMethod> = ProxyRpcMethodMap[M]['params'] extends void
  ? undefined
  : ProxyRpcMethodMap[M]['params'];

function useTypedProxyRpc<M extends ProxyRpcMethod>(method: M, options?: { timeoutMs?: number }) {
  return usePluginRpc<ProxyRpcParams<M>, ProxyRpcMethodMap[M]['result']>(method, options);
}

/**
 * Typed JSON-RPC method invokers bound directly to generated {@link ProxyRpcMethodMap}.
 * Long-running lifecycle, subscription fetch, and group latency operations use a 25s timeout.
 */
export function useProxyRpc() {
  const { invoke: getStatus } = useTypedProxyRpc(PROXY_METHODS.PROXY_GET_STATUS);
  const { invoke: setEnabled } = useTypedProxyRpc(
    PROXY_METHODS.PROXY_SET_ENABLED,
    LONG_RPC_OPTIONS,
  );
  const { invoke: setMode } = useTypedProxyRpc(PROXY_METHODS.PROXY_SET_MODE);
  const { invoke: setRoutingMode } = useTypedProxyRpc(
    PROXY_METHODS.PROXY_SET_ROUTING_MODE,
    LONG_RPC_OPTIONS,
  );
  const { invoke: setAutoUpdate } = useTypedProxyRpc(PROXY_METHODS.PROXY_SET_AUTO_UPDATE);
  const { invoke: rollbackNetwork } = useTypedProxyRpc(PROXY_METHODS.PROXY_ROLLBACK_NETWORK);
  const { invoke: listSubscriptions } = useTypedProxyRpc(PROXY_METHODS.SUBSCRIPTION_LIST);
  const { invoke: importSubscription } = useTypedProxyRpc(
    PROXY_METHODS.SUBSCRIPTION_IMPORT,
    LONG_RPC_OPTIONS,
  );
  const { invoke: refreshSubscription } = useTypedProxyRpc(
    PROXY_METHODS.SUBSCRIPTION_REFRESH,
    LONG_RPC_OPTIONS,
  );
  const { invoke: selectSubscription } = useTypedProxyRpc(
    PROXY_METHODS.SUBSCRIPTION_SELECT,
    LONG_RPC_OPTIONS,
  );
  const { invoke: deleteSubscription } = useTypedProxyRpc(PROXY_METHODS.SUBSCRIPTION_DELETE);
  const { invoke: listNodes } = useTypedProxyRpc(PROXY_METHODS.NODES_LIST);
  const { invoke: selectNode } = useTypedProxyRpc(PROXY_METHODS.NODES_SELECT);
  const { invoke: testDelay } = useTypedProxyRpc(PROXY_METHODS.NODES_TEST_DELAY);
  const { invoke: testGroupDelay } = useTypedProxyRpc(
    PROXY_METHODS.NODES_TEST_GROUP_DELAY,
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
