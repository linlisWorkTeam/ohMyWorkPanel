import { useState } from "react";
import { UiButton } from "../components/ui";
import type { Group, GroupState, Member } from "../types";

// Keep aligned with groups::team::is_project_cli. Detection status can change while an active member is offline.
const projectCli = new Set(["codex", "claude-code", "cursor", "opencode", "dsh"]);

export function protectedAdmin(group: Group, member: Member) {
  return group.groupKind === "project" && group.adminMemberId === member.id;
}

export function adminAction(group: Group, member: Member) {
  if (group.archived || group.isSystem || member.groupId !== group.id || member.systemLocked ||
      !member.isActive || member.runtimeStatus === "retiring" || member.invitePending) return null;
  if (group.groupKind === "chat" && (member.kind === "agent" || member.kind === "chatbot")) {
    return group.adminMemberId === member.id
      ? { id: null, label: "撤销默认响应" }
      : { id: member.id, label: "设为默认响应" };
  }
  if (group.groupKind !== "project" || protectedAdmin(group, member) ||
      member.kind !== "agent" || !projectCli.has(member.adapter ?? "")) return null;
  return { id: member.id, label: "设为项目管理员" };
}

export function ProjectAdminAction({ member, group, onAdmin, busy }: {
  member: Member;
  group: Group;
  onAdmin: (id: string | null) => void | Promise<string | undefined>;
  busy?: boolean;
}) {
  const [error, setError] = useState<string>();
  if (group.groupKind !== "project" || group.archived || group.isSystem || member.groupId !== group.id) return null;
  if (protectedAdmin(group, member)) return <span>如需移除，请先改派项目管理员。</span>;
  const action = adminAction(group, member);
  return action && <>
    <UiButton type="button" disabled={busy} onClick={async () => {
      setError(undefined);
      setError(await onAdmin(action.id) || undefined);
    }}>
      {action.label}
    </UiButton>
    {error && <p role="alert">{error}</p>}
  </>;
}

interface Change {
  group: Group;
  members: Member[];
  memberId: string | null;
  isCurrent: () => boolean;
  confirm: (question: string) => boolean;
}

// All menus and dialogs in one app instance share this latch, including clicks before React renders disabled.
export function createAdminSetter(
  update: (groupId: string, memberId: string | null) => Promise<GroupState>,
  setBusy: (busy: boolean) => void,
) {
  let pending = false;
  return async ({ group, members, memberId, isCurrent, confirm }: Change) => {
    if (pending || !isCurrent()) return null;
    const target = members.find(m => m.id === (memberId ?? group.adminMemberId) && m.groupId === group.id);
    if (!target || adminAction(group, target)?.id !== memberId) return null;
    if (group.groupKind === "project") {
      const previous = members.find(m => m.groupId === group.id && m.id === group.adminMemberId);
      const question = group.adminMemberId
        ? `将「${group.name}」的项目管理员从「${previous?.displayName ?? "原管理员"}」改派给「${target.displayName}」？系统会自动完成 A2A 交接。`
        : `将「${target.displayName}」设为「${group.name}」的首位项目管理员？`;
      if (!confirm(question + "\n新管理员负责维护项目长期记忆，成员个人记忆仍归本人。本次操作不会启动任务。")) return null;
    }
    pending = true;
    setBusy(true);
    try {
      const state = await update(group.id, memberId);
      if (!isCurrent() || state.group.id !== group.id || state.group.archived || state.group.adminMemberId !== memberId) return null;
      return state;
    } finally {
      pending = false;
      setBusy(false);
    }
  };
}
