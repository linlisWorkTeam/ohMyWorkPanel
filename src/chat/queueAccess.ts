import type { GroupState, QueueItem, TaskRun } from "../types";

export function mayManageQueue(ownerId: string, viewerId: string | null, isAdmin: boolean) {
  return isAdmin || Boolean(viewerId && viewerId === ownerId);
}

export function canDecide(item: Pick<QueueItem, "requesterMemberId">, viewerId: string | null, manager: boolean) {
  return manager || Boolean(viewerId && item.requesterMemberId === viewerId);
}

export function waitingPriority(item: QueueItem) {
  return item.priority ? 2 : item.reviewDecision || item.reviewRework ? 1 : 0;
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
  if (state.group.id !== run.groupId || !state.runs.some(r => r.id === run.id && r.status === run.status)) return null;
  // A paused conflict has its own decisions. Even queued or failed projections cannot bypass them.
  if (run.phase === "rule_conflict" || state.queue?.pending.some(q => q.runId === run.id && q.conflictKeywords?.length)) return null;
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
  if (state.queue && fromUser && ["failed", "cancelled", "interrupted"].includes(run.status)) return null;
  if (manager || (viewerId && source?.senderMemberId === viewerId)) return "legacy";
  return null;
}
