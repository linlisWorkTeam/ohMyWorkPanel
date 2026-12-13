import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import type { Goal } from "../types";

type Scope = { groupId?: string; account?: string; archived: boolean };
type Snapshot = { scope: Scope; items: Goal[]; error?: string };

export type GoalList = { items: Goal[]; error?: string; loaded: boolean; refresh: () => Promise<void> };

export function useGoalList(groupId?: string, account?: string, archived = false): GoalList {
  const scope = useMemo(() => ({ groupId, account, archived }), [groupId, account, archived]);
  const current = useRef(scope);
  const generation = useRef<symbol | null>(null);
  const [data, setData] = useState<Snapshot>();
  const visible = data?.scope === scope ? data : undefined;

  const refresh = useCallback(async () => {
    if (scope !== current.current || !scope.groupId) return;
    const request = Symbol();
    generation.current = request;
    try {
      const list = await api.listGoals(scope.groupId);
      if (request !== generation.current) return;
      setData({ scope, items: list.filter(goal => goal.groupId === scope.groupId) });
    } catch (error) {
      if (request === generation.current) setData({ scope, items: [], error: String(error) });
    }
  }, [scope]);

  useEffect(() => {
    current.current = scope;
    void refresh();
    return () => { generation.current = null; };
  }, [refresh, scope]);

  // The backend owns every dispatch. This timer only reads the latest state.
  useEffect(() => {
    if (visible?.scope.archived || !visible?.items.some(goal => goal.status === "active" || goal.inFlightRunId)) return;
    const timer = window.setTimeout(() => void refresh(), 4000);
    return () => window.clearTimeout(timer);
  }, [visible, refresh]);

  return { items: visible?.items ?? [], loaded: !!visible, error: visible?.error, refresh };
}
