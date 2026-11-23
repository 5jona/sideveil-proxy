import { type RefObject, useCallback, useRef, useState } from 'react';
import {
  formatProxyError,
  patchGroupDelays,
  patchNodeDelay,
  patchSelectedNode,
} from './nodeState.ts';
import type {
  NodesListResponse,
  ProxyGroupView,
  ProxyStatusResponse,
  SelectNodeParams,
  SelectNodeResponse,
  TestDelayParams,
  TestDelayResponse,
  TestGroupDelayParams,
  TestGroupDelayResponse,
} from './types.ts';

interface NodeActionDeps {
  statusRef: RefObject<ProxyStatusResponse>;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  selectNode: (params?: SelectNodeParams) => Promise<SelectNodeResponse>;
  testDelay: (params?: TestDelayParams) => Promise<TestDelayResponse>;
  testGroupDelay: (params?: TestGroupDelayParams) => Promise<TestGroupDelayResponse>;
}

/**
 * Node group state and in-place selection / latency-test handlers (zero full-list refetching).
 */
export function useProxyNodeActions({
  statusRef,
  triggerHaptic,
  pushToast,
  selectNode,
  testDelay,
  testGroupDelay,
}: NodeActionDeps) {
  const [groups, setGroups] = useState<ProxyGroupView[]>([]);
  const [nodesLive, setNodesLive] = useState(false);
  const [selectedGroupName, setSelectedGroupName] = useState<string | null>(null);
  const [testingNode, setTestingNode] = useState<string | null>(null);
  const [testingGroup, setTestingGroup] = useState<string | null>(null);

  const groupsRef = useRef(groups);
  groupsRef.current = groups;

  const applyNodesList = useCallback(
    (res: NodesListResponse | null | undefined) => {
      if (!res || !Array.isArray(res.groups)) return;
      setGroups(res.groups);
      setNodesLive(res.live ?? statusRef.current.running);
      setSelectedGroupName((prev) =>
        prev && res.groups.some((g) => g.name === prev) ? prev : (res.groups[0]?.name ?? null),
      );
    },
    [statusRef],
  );

  const handleSelectGroup = useCallback(
    (name: string) => {
      void triggerHaptic('tick');
      setSelectedGroupName(name);
    },
    [triggerHaptic],
  );

  const handleSelectNode = useCallback(
    (group: string, node: string) => {
      const target = groupsRef.current.find((item) => item.name === group);
      if (!target?.selectable || target.selected === node) return;
      const previousSelected = target.selected;
      void triggerHaptic('tick');
      setGroups((prev) => patchSelectedNode(prev, group, node));
      void selectNode({ group, node }).catch((err) => {
        setGroups((prev) => patchSelectedNode(prev, group, previousSelected));
        pushToast(formatProxyError(err), 'danger');
      });
    },
    [pushToast, selectNode, triggerHaptic],
  );

  const handleTestNodeDelay = useCallback(
    (node: string) => {
      if (!statusRef.current.running) {
        pushToast('代理尚未启动，请先启动后再测速', 'warning');
        return;
      }
      void triggerHaptic('tick');
      setTestingNode(node);
      void testDelay({ node })
        .then((res) => {
          if (res.error) {
            setGroups((prev) => patchNodeDelay(prev, node, null, false));
            pushToast(`节点测速失败：${formatProxyError(res.error)}`, 'danger');
            return;
          }
          const validDelay =
            typeof res.delayMs === 'number' && Number.isFinite(res.delayMs) && res.delayMs > 0
              ? res.delayMs
              : null;
          setGroups((prev) => patchNodeDelay(prev, node, validDelay, validDelay !== null));
        })
        .catch((err) => {
          setGroups((prev) => patchNodeDelay(prev, node, null, false));
          pushToast(formatProxyError(err), 'danger');
        })
        .finally(() => setTestingNode((prev) => (prev === node ? null : prev)));
    },
    [pushToast, statusRef, testDelay, triggerHaptic],
  );

  const handleTestGroupDelay = useCallback(
    (group: string) => {
      if (!statusRef.current.running) {
        pushToast('代理尚未启动，请先启动后再测速', 'warning');
        return;
      }
      void triggerHaptic('click');
      setTestingGroup(group);
      void testGroupDelay({ group })
        .then((res) => {
          if (!res?.delays) return;
          setGroups((prev) => patchGroupDelays(prev, res.delays, group));
          const values = Object.values(res.delays);
          const okCount = values.filter(
            (ms) => typeof ms === 'number' && Number.isFinite(ms) && ms > 0,
          ).length;
          if (okCount === 0) {
            pushToast('整组测速完成，暂无可用节点', 'warning');
          } else {
            pushToast(`整组测速完成（${okCount} 个节点可用）`, 'success');
          }
        })
        .catch((err) => pushToast(formatProxyError(err), 'danger'))
        .finally(() => setTestingGroup((prev) => (prev === group ? null : prev)));
    },
    [pushToast, statusRef, testGroupDelay, triggerHaptic],
  );

  return {
    groups,
    nodesLive,
    setNodesLive,
    selectedGroupName,
    testingNode,
    testingGroup,
    applyNodesList,
    handleSelectGroup,
    handleSelectNode,
    handleTestNodeDelay,
    handleTestGroupDelay,
  };
}
