import { dispatchableMember } from "../members/memberForm";
import type { CollaborationCard, GroupState, QueueItem, TaskRun } from "../types";

export function mayManageQueue(ownerId: string, viewerId: string | null, isAdmin: boolean) {
  return isAdmin || Boolean(viewerId && viewerId === ownerId);
}

export function canDecide(item: Pick<QueueItem, "requesterMemberId">, viewerId: string | null, manager: boolean) {
  return manager || Boolean(viewerId && item.requesterMemberId === viewerId);
}

// An older single-hop request has no depth; a third hop cannot ask a fourth group.
export function validDepth({ depth = 1, status }: CollaborationCard) {
  return depth === 1 || depth === 2 || (depth === 3 && status !== "forwarded");
}

export function holdsSlot(card: CollaborationCard) {
  return card.holding ?? (card.waitMode === "hold" && ["pending", "retrying", "forwarded"].includes(card.status));
}

export function activeRequests(state?: GroupState) {
  return Array.isArray(state?.collaborations) ? state.collaborations.filter(card =>
    card?.direction === "outgoing" && validDepth(card) && ["pending", "retrying", "manual", "forwarded"].includes(card.status),
  ) : [];
}

export function waitingPriority(item: QueueItem) {
  if (item.priority) return 5;
  if (item.reviewDecision || item.reviewRework) return 4;
  switch (item.collaborationPriority ?? item.goalPriority) {
    case "resume": return 3;
    case "high": return 2;
    case "low": return 0;
    default: return 1;
  }
}

export function moveWaiting(waiting: QueueItem[], sourceId: string, targetId: string) {
  const from = waiting.findIndex(item => item.runId === sourceId);
  const to = waiting.findIndex(item => item.runId === targetId);
  if (from < 0 || to < 0 || from === to || waitingPriority(waiting[from]) !== waitingPriority(waiting[to])) return null;
  const order = waiting.map(item => item.runId);
  order.splice(from, 1);
  order.splice(to, 0, sourceId);
  return order;
}

/** The details pane may still refer to a run that has finished or changed groups. */
export function runRoute(state: GroupState, run: TaskRun, viewerId: string | null, manager: boolean) {
  if (run.agentMemberId && ["failed", "cancelled", "interrupted", "changes_requested"].includes(run.status) &&
      !state.members.some(m => m.id === run.agentMemberId && dispatchableMember(m))) return null;
  if (state.group.archived || state.group.id !== run.groupId || !state.runs.some(r => r.id === run.id && r.status === run.status)) return null;
  // A paused conflict has its own decisions. Even queued or failed projections cannot bypass them.
  if (run.phase === "rule_conflict" || state.queue?.pending.some(q => q.runId === run.id && q.conflictKeywords?.length)) return null;
  if ((state.isolatedCollaborationRunIds?.includes(run.id) || state.queue?.goalRunIds?.includes(run.id)) &&
      !["queued", "running", "awaiting_review"].includes(run.status)) return null;
  const review = state.reworks?.[run.id];
  if (review) {
    if (run.status === "changes_requested") return null;
    if (run.status === "awaiting_review") return canDecide(review, viewerId, manager) ? "legacy" : null;
    if (review.decision && run.status !== "queued" && run.status !== "running") return null;
  }
  const running = state.queue?.running;
  if (run.status === "running" && running?.runId === run.id) {
    return canDecide(running, viewerId, manager) ? "legacy" : null;
  }
  const item = (run.status === "queued" ? state.queue?.waiting : state.queue?.pending)?.find(q => q.runId === run.id);
  if (item?.resumable) return null; // Use the explicit resume decision, never legacy retry.
  if (item) return canDecide(item, viewerId, manager) ? "queue" : null;
  const source = state.messages.find(m => m.id === run.rootMessageId);
  const fromUser = source && state.members.some(m => m.id === source.senderMemberId && m.kind === "user");
  const direct = source?.groupId === run.groupId && source.status === "completed" &&
    !source.parentRunId && !run.parentRunId && run.depth === 0;
  // Chat also has a queue projection, but direct chats have no project resume decision.
  if (state.queue && fromUser && ["failed", "cancelled", "interrupted"].includes(run.status)) {
    if (state.group.groupKind !== "chat" || !direct || run.status !== "interrupted") return null;
  }
  if (!manager && state.group.groupKind === "chat") {
    const active = viewerId && state.members.some(member => member.id === viewerId &&
      member.groupId === run.groupId && member.kind === "user" && member.isActive);
    return direct && active && source.senderMemberId === viewerId ? "legacy" : null;
  }
  if (manager || (viewerId && source?.senderMemberId === viewerId)) return "legacy";
  return null;
}
