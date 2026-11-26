import {
  type RpcInvokeArgs,
  type TypedPluginClientOptions,
  usePluginEvent,
  useTypedPluginClient,
} from '@gojona/sideveil-sdk';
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

const SINGLE_DELAY_RPC_TIMEOUT_MS = 20_000;
const LONG_RPC_TIMEOUT_MS = 30_000;

const PROXY_CLIENT_OPTIONS: TypedPluginClientOptions<ProxyRpcMethodMap> = {
  methodTimeouts: {
    [PROXY_METHODS.PROXY_SET_ENABLED]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.PROXY_ROLLBACK_NETWORK]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.PROXY_UPDATE_ADVANCED_CONFIG]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.PROXY_SET_APP_ROUTING]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.PROXY_TOGGLE_APP_PACKAGE]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.PROXY_RUN_DIAGNOSTICS]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.PROXY_TEST_CONNECTIVITY]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.PROXY_CHECK_EGRESS_IP]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.PROXY_UPDATE_SUBSCRIPTION]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.CORE_CHECK_UPDATE]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.CORE_START_UPDATE]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.CORE_ROLLBACK]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.CORE_RESTORE_BUNDLED]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.SUBSCRIPTION_IMPORT]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.SUBSCRIPTION_REFRESH]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.SUBSCRIPTION_SELECT]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.SUBSCRIPTION_DELETE]: LONG_RPC_TIMEOUT_MS,
    [PROXY_METHODS.NODES_TEST_DELAY]: SINGLE_DELAY_RPC_TIMEOUT_MS,
    [PROXY_METHODS.NODES_TEST_GROUP_DELAY]: LONG_RPC_TIMEOUT_MS,
  },
};

/**
 * Zero-re-render typed JSON-RPC method invokers backed by {@link useTypedPluginClient} and
 * generated {@link ProxyRpcMethodMap}.
 */
export function useProxyRpc() {
  const client = useTypedPluginClient<ProxyRpcMethodMap, ProxyEventPayloadMap>(
    PROXY_CLIENT_OPTIONS,
  );

  return useMemo(() => {
    const bind =
      <M extends keyof ProxyRpcMethodMap>(method: M) =>
      (...args: RpcInvokeArgs<ProxyRpcMethodMap[M]['params']>) =>
        client.invoke(method, ...args);

    return {
      getStatus: bind(PROXY_METHODS.PROXY_GET_STATUS),
      setEnabled: bind(PROXY_METHODS.PROXY_SET_ENABLED),
      setMode: bind(PROXY_METHODS.PROXY_SET_MODE),
      setAutoUpdate: bind(PROXY_METHODS.PROXY_SET_AUTO_UPDATE),
      rollbackNetwork: bind(PROXY_METHODS.PROXY_ROLLBACK_NETWORK),
      getSettings: bind(PROXY_METHODS.PROXY_GET_SETTINGS),
      updateAdvancedConfig: bind(PROXY_METHODS.PROXY_UPDATE_ADVANCED_CONFIG),
      setAppRouting: bind(PROXY_METHODS.PROXY_SET_APP_ROUTING),
      toggleAppPackage: bind(PROXY_METHODS.PROXY_TOGGLE_APP_PACKAGE),
      closeConnections: bind(PROXY_METHODS.PROXY_CLOSE_CONNECTIONS),
      getTraffic: bind(PROXY_METHODS.PROXY_GET_TRAFFIC),
      listConnections: bind(PROXY_METHODS.PROXY_LIST_CONNECTIONS),
      runDiagnostics: bind(PROXY_METHODS.PROXY_RUN_DIAGNOSTICS),
      testConnectivity: bind(PROXY_METHODS.PROXY_TEST_CONNECTIVITY),
      checkEgressIp: bind(PROXY_METHODS.PROXY_CHECK_EGRESS_IP),
      updateSubscription: bind(PROXY_METHODS.PROXY_UPDATE_SUBSCRIPTION),
      checkCoreUpdate: bind(PROXY_METHODS.CORE_CHECK_UPDATE),
      startCoreUpdate: bind(PROXY_METHODS.CORE_START_UPDATE),
      getCoreUpdateStatus: bind(PROXY_METHODS.CORE_GET_UPDATE_STATUS),
      rollbackCore: bind(PROXY_METHODS.CORE_ROLLBACK),
      restoreBundledCore: bind(PROXY_METHODS.CORE_RESTORE_BUNDLED),
      listSubscriptions: bind(PROXY_METHODS.SUBSCRIPTION_LIST),
      importSubscription: bind(PROXY_METHODS.SUBSCRIPTION_IMPORT),
      refreshSubscription: bind(PROXY_METHODS.SUBSCRIPTION_REFRESH),
      selectSubscription: bind(PROXY_METHODS.SUBSCRIPTION_SELECT),
      deleteSubscription: bind(PROXY_METHODS.SUBSCRIPTION_DELETE),
      listNodes: bind(PROXY_METHODS.NODES_LIST),
      selectNode: bind(PROXY_METHODS.NODES_SELECT),
      testDelay: bind(PROXY_METHODS.NODES_TEST_DELAY),
      testGroupDelay: bind(PROXY_METHODS.NODES_TEST_GROUP_DELAY),
    };
  }, [client]);
}
