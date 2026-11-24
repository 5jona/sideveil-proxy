/**
 * Strategy group state and in-place node selection / latency-probe action hooks.
 */

import { type RefObject, useCallback, useMemo, useRef, useState } from 'react';
import { formatProxyError } from './errors.ts';
import {
  loadGroupPrefs,
  type ProxyGroupPrefs,
  rememberSelectedGroup,
  resolveSelectedGroup,
  saveGroupPrefs,
} from './groupPrefs.ts';
import { patchGroupDelays, patchNodeDelay, patchSelectedNode } from './nodeState.ts';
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

/** Dependencies injected into {@link useProxyNodeActions}. */
export interface NodeActionDeps {
  statusRef: RefObject<ProxyStatusResponse>;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  selectNode: (params: SelectNodeParams) => Promise<SelectNodeResponse>;
  testDelay: (params: TestDelayParams) => Promise<TestDelayResponse>;
  testGroupDelay: (params: TestGroupDelayParams) => Promise<TestGroupDelayResponse>;
}

/**
 * Manages strategy group state, concurrent single-node delay test tracking (`Set<string>`),
 * and race-guarded optimistic node selection without full-list refetch thrashing.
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
  const prefsRef = useRef<ProxyGroupPrefs | null>(null);
  if (prefsRef.current === null) {
    prefsRef.current = loadGroupPrefs();
  }
  const [selectedGroupName, setSelectedGroupName] = useState<string | null>(null);
  const [sortByDelay, setSortByDelay] = useState<boolean>(
    () => prefsRef.current?.sortByDelay ?? false,
  );
  const [testingNodes, setTestingNodes] = useState<ReadonlySet<string>>(() => new Set());
  const [testingGroup, setTestingGroup] = useState<string | null>(null);

  const groupsRef = useRef(groups);
  groupsRef.current = groups;
  const testingNodesRef = useRef<Set<string>>(new Set());
  const selectSeqByGroupRef = useRef<Map<string, number>>(new Map());

  const testingNode = useMemo(() => testingNodes.values().next().value ?? null, [testingNodes]);

  const applyNodesList = useCallback(
    (res: NodesListResponse | null | undefined, subscriptionId?: string | null) => {
      if (!res || !Array.isArray(res.groups)) return;
      const effectiveSubId =
        subscriptionId !== undefined ? subscriptionId : statusRef.current.activeSubscriptionId;
      const prefs = prefsRef.current ?? loadGroupPrefs();
      prefsRef.current = prefs;
      setGroups(res.groups);
      setNodesLive(res.live);
      setSelectedGroupName((prev) => resolveSelectedGroup(res.groups, prev, prefs, effectiveSubId));
    },
    [statusRef],
  );

  const handleSelectGroup = useCallback(
    (name: string) => {
      void triggerHaptic('tick');
      setSelectedGroupName(name);
      const current = prefsRef.current ?? loadGroupPrefs();
      const updated = rememberSelectedGroup(current, statusRef.current.activeSubscriptionId, name);
      prefsRef.current = updated;
      saveGroupPrefs(updated);
    },
    [statusRef, triggerHaptic],
  );

  const selectGlobalGroupIfPresent = useCallback((candidateGroups?: readonly ProxyGroupView[]) => {
    const source = candidateGroups ?? groupsRef.current;
    const globalGroup = source.find((item) => item.name.toUpperCase() === 'GLOBAL');
    if (globalGroup) {
      setSelectedGroupName(globalGroup.name);
    }
  }, []);

  const handleToggleSortByDelay = useCallback(() => {
    void triggerHaptic('tick');
    setSortByDelay((prev) => {
      const next = !prev;
      const current = prefsRef.current ?? loadGroupPrefs();
      const updated: ProxyGroupPrefs = { ...current, sortByDelay: next };
      prefsRef.current = updated;
      saveGroupPrefs(updated);
      return next;
    });
  }, [triggerHaptic]);

  const handleSelectNode = useCallback(
    (group: string, node: string) => {
      const target = groupsRef.current.find((item) => item.name === group);
      if (!target?.selectable || target.selected === node) return;
      const previousSelected = target.selected;
      const seq = (selectSeqByGroupRef.current.get(group) ?? 0) + 1;
      selectSeqByGroupRef.current.set(group, seq);

      void triggerHaptic('tick');
      setGroups((prev) => patchSelectedNode(prev, group, node));
      void selectNode({ group, node }).catch((err) => {
        if (selectSeqByGroupRef.current.get(group) !== seq) {
          return;
        }
        setGroups((prev) => {
          const current = prev.find((item) => item.name === group);
          if (!current || current.selected !== node) return prev;
          return patchSelectedNode(prev, group, previousSelected);
        });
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
      if (testingNodesRef.current.has(node)) return;

      void triggerHaptic('tick');
      testingNodesRef.current.add(node);
      setTestingNodes(new Set(testingNodesRef.current));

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
        .finally(() => {
          testingNodesRef.current.delete(node);
          setTestingNodes(new Set(testingNodesRef.current));
        });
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
    sortByDelay,
    testingNode,
    testingNodes,
    testingGroup,
    applyNodesList,
    selectGlobalGroupIfPresent,
    handleSelectGroup,
    handleToggleSortByDelay,
    handleSelectNode,
    handleTestNodeDelay,
    handleTestGroupDelay,
  };
}
