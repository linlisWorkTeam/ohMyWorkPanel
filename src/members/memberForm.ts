import { isBuiltinAgent } from "../agents/adaptersCatalog";
import type { Group, Member } from "../types";

/** Project groups: at most one active chatbot. Chat groups: unlimited. */
export function groupHasActiveChatbot(members: Member[]): boolean {
  return members.some((m) => m.isActive && m.kind === "chatbot");
}

export function chatbotSlotTaken(group: Group | null | undefined, members: Member[]): boolean {
  if (!group || group.groupKind === "chat") return false;
  return groupHasActiveChatbot(members);
}

export type UserAddMode = "create" | "link" | "invite";

/** Whether add-user form can submit for the given mode. */
export function canSubmitUserMember(
  mode: UserAddMode,
  opts: { loginUsername: string; loginPassword: string; existingAuthUserId: string },
): boolean {
  if (mode === "invite") return true;
  if (mode === "link") return Boolean(opts.existingAuthUserId.trim());
  return Boolean(opts.loginUsername.trim() && opts.loginPassword);
}

/** A stale pending row must never invoke the permanent member deletion endpoint. */
export function memberRosterAction(member: Member): "remove" | "delete" | "revoke" {
  if (member.invitePending) return "revoke";
  if (!member.isActive) return "delete";
  return "remove";
}

type WorkerIdentity = { kind?: string; adapter?: string | null };

export function unsupportedWorker(member: WorkerIdentity) {
  if (member.kind === "chatbot") return member.adapter === "connecter-remote";
  return member.kind === "agent" && !isBuiltinAgent(member.adapter);
}

// Historical records stay in the roster even when they can no longer receive work.
export function availableMember(member: WorkerIdentity & { isActive: boolean; runtimeStatus?: string | null }) {
  return member.isActive && member.runtimeStatus !== "retiring" && !unsupportedWorker(member);
}

// A failed detection prevents new work, but the member must remain editable and testable.
const disabled = { label: "已禁用", notice: "执行成员已禁用，当前不可用，请联系管理员或选择其他成员。" };
const unavailable = { label: "不可用", notice: "执行成员当前不可用，请联系管理员检查环境并重新检测。" };

export function blockedRuntime(member: Member) {
  if (member.kind === "user") return null;
  switch (member.runtimeStatus) {
    case "disabled": return disabled;
    case "missing":
    case "unavailable": return unavailable;
    default: return null;
  }
}

export function dispatchableMember(member: Member) {
  return availableMember(member) && !blockedRuntime(member);
}

export function canDetectMember(member: Member) {
  return availableMember(member) && member.kind !== "user" && !member.systemLocked && member.runtimeStatus !== "disabled";
}
