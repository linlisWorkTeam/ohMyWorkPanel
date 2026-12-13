import type { Member, QueueState, TaskRun } from "../types";
import { projectSceneAgents, type SceneRunInput } from "./sceneModel";

type Actor = Pick<Member, "id" | "groupId" | "kind" | "isActive" | "displayName" | "roleDescription" | "adapter">;
type Activity = Pick<TaskRun, "id" | "groupId" | "agentMemberId" | "status" | "phase" | "createdAt">;

/** The queue projection may cover older work outside the current message window. */
export function sceneActivity(groupId: string, members: Actor[], runs: Activity[], queue?: QueueState) {
  const actors = members.filter(m => m.groupId === groupId && m.isActive
    && (m.kind === "agent" || m.kind === "chatbot"));
  const local = runs.filter(r => r.groupId === groupId).sort((a, b) => a.createdAt - b.createdAt);
  const events: SceneRunInput[] = local.map(r => ({
    memberId: r.agentMemberId, status: r.status, phase: r.phase,
  }));
  // projectSceneAgents consumes the last state per member. A newer queued
  // demand must not hide work in progress or a decision that still blocks it.
  for (const run of local) {
    if (run.status === "queued") events.push({ memberId: run.agentMemberId, status: "queued" });
  }
  for (const item of queue?.waiting ?? []) {
    events.push({ memberId: item.agentMemberId, status: "queued" });
  }
  for (const item of queue?.pending ?? []) {
    const paused = item.resumable || item.reviewDecision || item.conflictKeywords?.length;
    events.push({ memberId: item.agentMemberId, status: paused ? "paused" : "failed" });
  }
  for (const run of local) {
    if (run.status === "running") {
      events.push({ memberId: run.agentMemberId, status: run.status, phase: run.phase });
    }
  }
  const active = queue?.running;
  if (active) {
    const run = local.find(r => r.id === active.runId && r.agentMemberId === active.agentMemberId);
    if (!run || run.status === "running") {
      events.push({ memberId: active.agentMemberId, status: "running", phase: run?.phase });
    }
  }
  return projectSceneAgents(actors.map(m => ({
    id: m.id, name: m.displayName, role: m.roleDescription, adapter: m.adapter ?? "",
  })), events);
}
