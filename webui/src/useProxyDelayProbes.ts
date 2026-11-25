/**
 * Epoch-guarded single-node and full-group latency probe state & action handlers.
 */

import {
  type Dispatch,
  type RefObject,
  type SetStateAction,
  useCallback,
  useMemo,
  useRef,
  useState,
} from 'react';
import { formatDelayProbeError, formatProxyError } from './errors.ts';
import { patchGroupDelays, patchNodeDelay } from './nodeState.ts';
import {
  type NodesListResponse,
  PROXY_DEFAULTS,
  type ProxyGroupView,
  type ProxyStatusResponse,
  type TestDelayParams,
  type TestDelayResponse,
  type TestGroupDelayParams,
  type TestGroupDelayResponse,
} from './types.ts';

export interface DelayProbeDeps {
  mountedRef: RefObject<boolean>;
  statusRef: RefObject<ProxyStatusResponse>;
  setGroups: Dispatch<SetStateAction<ProxyGroupView[]>>;
  applyNodesList: (res: NodesListResponse | null | undefined, subId?: string | null) => void;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  listNodes: () => Promise<NodesListResponse>;
  testDelay: (params: TestDelayParams) => Promise<TestDelayResponse>;
  testGroupDelay: (params: TestGroupDelayParams) => Promise<TestGroupDelayResponse>;
}

/**
 * Manages concurrent single-node probes (`Set<string>`), non-reentrant group probes,
 * and epoch invalidation when proxy core stops or active subscription changes.
 */
export function useProxyDelayProbes({
  mountedRef,
  statusRef,
  setGroups,
  applyNodesList,
  triggerHaptic,
  pushToast,
  listNodes,
  testDelay,
  testGroupDelay,
}: DelayProbeDeps) {
  const [testingNodes, setTestingNodes] = useState<ReadonlySet<string>>(() => new Set());
  const [testingGroup, setTestingGroup] = useState<string | null>(null);

  const probeEpochRef = useRef(0);
  const testingNodesRef = useRef<Set<string>>(new Set());
  const testingGroupRef = useRef<string | null>(null);

  const testingNode = useMemo(() => testingNodes.values().next().value ?? null, [testingNodes]);

  const resetInFlightProbes = useCallback(() => {
    probeEpochRef.current += 1;
    if (testingNodesRef.current.size > 0) {
      testingNodesRef.current.clear();
      setTestingNodes(new Set());
    }
    if (testingGroupRef.current !== null) {
      testingGroupRef.current = null;
      setTestingGroup(null);
    }
  }, []);

  const handleTestNodeDelay = useCallback(
    (node: string) => {
      if (!statusRef.current.running) {
        pushToast('代理尚未启动，请先启动后再测速', 'warning');
        return;
      }
      if (testingNodesRef.current.has(node)) return;

      const epoch = probeEpochRef.current;
      void triggerHaptic('tick');
      testingNodesRef.current.add(node);
      setTestingNodes(new Set(testingNodesRef.current));

      void testDelay({ node, timeoutMs: PROXY_DEFAULTS.DEFAULT_DELAY_TIMEOUT_MS })
        .then((res) => {
          if (
            !mountedRef.current ||
            probeEpochRef.current !== epoch ||
            !statusRef.current.running
          ) {
            return;
          }
          if (res.error) {
            setGroups((prev) => patchNodeDelay(prev, node, null, false));
            pushToast(formatDelayProbeError(res.error), 'danger');
            return;
          }
          const validDelay =
            typeof res.delayMs === 'number' && Number.isFinite(res.delayMs) && res.delayMs > 0
              ? res.delayMs
              : null;
          setGroups((prev) => patchNodeDelay(prev, node, validDelay, validDelay !== null));
          if (validDelay === null) {
            pushToast(`节点「${node}」探测超时`, 'warning');
          }
        })
        .catch((err) => {
          if (
            !mountedRef.current ||
            probeEpochRef.current !== epoch ||
            !statusRef.current.running
          ) {
            return;
          }
          setGroups((prev) => patchNodeDelay(prev, node, null, false));
          pushToast(formatDelayProbeError(err), 'danger');
        })
        .finally(() => {
          if (!mountedRef.current || probeEpochRef.current !== epoch) return;
          testingNodesRef.current.delete(node);
          setTestingNodes(new Set(testingNodesRef.current));
        });
    },
    [mountedRef, pushToast, setGroups, statusRef, testDelay, triggerHaptic],
  );

  const handleTestGroupDelay = useCallback(
    (group: string) => {
      if (!statusRef.current.running) {
        pushToast('代理尚未启动，请先启动后再测速', 'warning');
        return;
      }
      if (testingGroupRef.current !== null) return;

      const epoch = probeEpochRef.current;
      void triggerHaptic('click');
      testingGroupRef.current = group;
      setTestingGroup(group);

      void testGroupDelay({ group, timeoutMs: PROXY_DEFAULTS.DEFAULT_DELAY_TIMEOUT_MS })
        .then(async (res) => {
          if (
            !mountedRef.current ||
            probeEpochRef.current !== epoch ||
            !statusRef.current.running
          ) {
            return;
          }
          const delays = res?.delays ?? {};
          setGroups((prev) => patchGroupDelays(prev, delays, group));
          const okCount = Object.values(delays).filter(
            (ms) => typeof ms === 'number' && Number.isFinite(ms) && ms > 0,
          ).length;
          if (okCount === 0) {
            pushToast('整组节点均无响应，请检查订阅节点或前往「连接」页运行连通性诊断', 'warning');
          } else {
            pushToast(`整组测速完成（${okCount} 个节点可用）`, 'success');
          }
          const latest = await listNodes().catch(() => null);
          if (mountedRef.current && probeEpochRef.current === epoch && latest) {
            applyNodesList(latest);
          }
        })
        .catch((err) => {
          if (
            !mountedRef.current ||
            probeEpochRef.current !== epoch ||
            !statusRef.current.running
          ) {
            return;
          }
          pushToast(formatProxyError(err), 'danger');
        })
        .finally(() => {
          if (!mountedRef.current || probeEpochRef.current !== epoch) return;
          if (testingGroupRef.current === group) {
            testingGroupRef.current = null;
            setTestingGroup(null);
          }
        });
    },
    [
      applyNodesList,
      listNodes,
      mountedRef,
      pushToast,
      setGroups,
      statusRef,
      testGroupDelay,
      triggerHaptic,
    ],
  );

  return {
    testingNode,
    testingNodes,
    testingGroup,
    resetInFlightProbes,
    handleTestNodeDelay,
    handleTestGroupDelay,
  };
}
