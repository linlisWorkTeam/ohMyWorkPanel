import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../api";
import type { AgentGitDecision, AgentGitView, Group } from "../types";

type Result = { scope: string; view?: AgentGitView; error?: string };

export interface GitActions {
  view?: AgentGitView;
  error?: string;
  busy: boolean;
  update: (id?: string, decision?: AgentGitDecision) => Promise<void>;
}

// Queue snapshots carry an opaque revision, not a permission grant. Only a
// matching server response may expose decisions. Stream deltas do not refetch.
export function useAgentGitActions(group: Group | undefined, revision: string | null | undefined,
  viewer: string | null, manager: boolean): GitActions | undefined {
  const groupId = group?.id;
  const scope = revision && group && !group.isSystem && group.groupKind !== "chat"
    ? JSON.stringify([groupId, revision, viewer, manager, group.ownerMemberId])
    : null;
  const [result, setResult] = useState<Result>();
  const latest = useRef<symbol | null>(null);
  const update = useCallback(async (id?: string, decision?: AgentGitDecision) => {
    if (!scope || !groupId) return;
    const request = Symbol();
    latest.current = request;
    setResult(undefined);
    try {
      const view = id && decision
        ? await api.decideAgentGitAction(groupId, id, decision)
        : await api.listAgentGitActions(groupId);
      if (latest.current === request) setResult({ scope, view });
    } catch (e) {
      if (latest.current === request) setResult({ scope, error: e instanceof Error ? e.message : String(e) });
    }
  }, [scope, groupId]);

  useEffect(() => {
    void update();
    return () => { latest.current = null; };
  }, [update]);

  if (!scope) return;
  if (result?.scope !== scope) return { busy: true, update };
  return { busy: false, update, view: result.view, error: result.error };
}
