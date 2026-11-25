/**
 * Strategy group state, persistent group preferences, and optimistic node selection hooks.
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
import { patchSelectedNode, resolveEffectiveChain } from './nodeState.ts';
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
import { useProxyDelayProbes } from './useProxyDelayProbes.ts';

/** Dependencies injected into {@link useProxyNodeActions}. */
export interface NodeActionDeps {
  mountedRef: RefObject<boolean>;
  statusRef: RefObject<ProxyStatusResponse>;
  triggerHaptic: (kind: 'click' | 'tick' | 'heavy') => Promise<void> | void;
  pushToast: (message: string, tone?: 'info' | 'success' | 'warning' | 'danger') => void;
  listNodes: () => Promise<NodesListResponse>;
  selectNode: (params: SelectNodeParams) => Promise<SelectNodeResponse>;
  testDelay: (params: TestDelayParams) => Promise<TestDelayResponse>;
  testGroupDelay: (params: TestGroupDelayParams) => Promise<TestGroupDelayResponse>;
}

/**
 * Manages strategy group state, effective multi-level selection chains,
 * race-guarded node selection, and latency probing.
 */
export function useProxyNodeActions({
  mountedRef,
  statusRef,
  triggerHaptic,
  pushToast,
  listNodes,
  selectNode,
  testDelay,
  testGroupDelay,
}: NodeActionDeps) {
  const [groups, setGroups] = useState<ProxyGroupView[]>([]);
  const [nodesLive, setNodesLiveState] = useState(false);
  const prefsRef = useRef<ProxyGroupPrefs | null>(null);
  if (prefsRef.current === null) {
    prefsRef.current = loadGroupPrefs();
  }
  const [selectedGroupName, setSelectedGroupName] = useState<string | null>(null);
  const [sortByDelay, setSortByDelay] = useState<boolean>(
    () => prefsRef.current?.sortByDelay ?? false,
  );

  const groupsRef = useRef(groups);
  groupsRef.current = groups;
  const nodesLiveRef = useRef(nodesLive);
  nodesLiveRef.current = nodesLive;
  const lastSubIdRef = useRef<string | undefined>(undefined);
  const selectSeqByGroupRef = useRef<Map<string, number>>(new Map());
  const resetProbesRef = useRef<() => void>(() => {});

  const activeGroup = useMemo(() => {
    if (groups.length === 0) return null;
    return groups.find((item) => item.name === selectedGroupName) ?? groups[0] ?? null;
  }, [groups, selectedGroupName]);

  const effectiveChain = useMemo(
    () => (activeGroup ? resolveEffectiveChain(groups, activeGroup.name) : []),
    [activeGroup, groups],
  );

  const setNodesLive = useCallback((live: boolean) => {
    nodesLiveRef.current = live;
    setNodesLiveState(live);
    if (!live) {
      resetProbesRef.current();
    }
  }, []);

  const applyNodesList = useCallback(
    (res: NodesListResponse | null | undefined, subscriptionId?: string | null) => {
      if (!res || !Array.isArray(res.groups)) return;
      const effectiveSubId =
        subscriptionId !== undefined
          ? (subscriptionId ?? undefined)
          : statusRef.current.activeSubscriptionId;
      if (lastSubIdRef.current !== effectiveSubId || !res.live) {
        lastSubIdRef.current = effectiveSubId;
        resetProbesRef.current();
      }
      const prefs = prefsRef.current ?? loadGroupPrefs();
      prefsRef.current = prefs;
      nodesLiveRef.current = res.live;
      setGroups(res.groups);
      setNodesLiveState(res.live);
      setSelectedGroupName((prev) => resolveSelectedGroup(res.groups, prev, prefs, effectiveSubId));
    },
    [statusRef],
  );

  const probes = useProxyDelayProbes({
    mountedRef,
    statusRef,
    setGroups,
    applyNodesList,
    triggerHaptic,
    pushToast,
    listNodes,
    testDelay,
    testGroupDelay,
  });
  resetProbesRef.current = probes.resetInFlightProbes;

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
        if (!mountedRef.current || selectSeqByGroupRef.current.get(group) !== seq) {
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
    [mountedRef, pushToast, selectNode, triggerHaptic],
  );

  return {
    groups,
    activeGroup,
    effectiveChain,
    nodesLive,
    nodesLiveRef,
    setNodesLive,
    selectedGroupName,
    sortByDelay,
    ...probes,
    applyNodesList,
    selectGlobalGroupIfPresent,
    handleSelectGroup,
    handleToggleSortByDelay,
    handleSelectNode,
  };
}
