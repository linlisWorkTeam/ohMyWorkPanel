import type { Goal, Group, ProjectVersion, VersionBoard } from "../types";

export const projectGoals = (group: Group) => group.groupKind !== "chat" && !group.isSystem;

export const occupiesSlot = (goal: Goal) =>
  goal.status === "active" || goal.status === "awaiting_approval" || goal.status === "awaiting_acceptance";

export function pendingChange(goal: Goal) {
  const proposal = goal.brief?.proposal;
  if (!proposal || !["active", "paused", "awaiting_approval", "awaiting_acceptance"].includes(goal.status)) return;
  if (!["pause", "resume", "revise", "abort"].includes(proposal.action) ||
      typeof proposal.decisionId !== "string" || !proposal.decisionId.trim() ||
      typeof proposal.plan !== "string" || !proposal.plan.trim()) return;
  return proposal;
}

export const selectedGoal = (goals: Goal[]) =>
  goals.find(pendingChange) ?? goals.find(occupiesSlot) ?? goals.find(goal => goal.status === "paused") ?? goals[0];

export function goalVersions(board: VersionBoard, groupId: string) {
  const versions = board.versions.filter(version => version.groupId === groupId);
  const current = !board.conflictVersionIds?.length ? versions.find(version =>
    version.id === board.activeVersionId && version.status !== "released" && version.releasedAt == null,
  ) : undefined;
  return { versions, current };
}

export type GoalVersions = { versions: ProjectVersion[]; current?: ProjectVersion };

// Per-round approval does not accept a delivery. The decision must refer to the
// exact last round, even when the goal has been returned and run more than once.
export function acceptanceReady(goal: Goal) {
  const receipt = goal.acceptance;
  const round = goal.rounds.at(-1);
  return goal.status === "awaiting_acceptance" && !!receipt && !!round && round.verdict === "goal_met" &&
    round.index === receipt.roundIndex && typeof receipt.decisionId === "string" && !!receipt.decisionId.trim() &&
    validEvidence(receipt.evidence) && round.evidence?.length === receipt.evidence.length &&
    round.evidence.every((line, i) => line === receipt.evidence[i]);
}

export function validEvidence(value: unknown): value is string[] {
  return Array.isArray(value) && value.length > 0 && value.length <= 8 &&
    value.every(line => typeof line === "string" && line.trim().length > 0 && !/[\r\n]/.test(line));
}
