import type { Group, Member } from "../types";
import { protectedAdmin } from "./projectAdmin";

export function canRemoveWorker(group: Group, member: Member) {
  return (member.kind === "agent" || member.kind === "chatbot") && member.groupId === group.id &&
    !group.archived && !group.isSystem && !member.systemLocked && !member.invitePending &&
    !protectedAdmin(group, member) && member.id !== group.ownerMemberId && member.runtimeStatus !== "retiring";
}

type Remove = (groupId: string, memberId: string) => Promise<void>;

export function createWorkerRemoval(client: { removeMember: Remove; purgeMember: Remove }) {
  const pending = new Set<string>();
  return async (group: Group, member: Member, purge: boolean, confirm: (message: string) => boolean) => {
    if (pending.has(member.id) || !canRemoveWorker(group, member) || (!member.isActive && !purge)) return false;
    const action = purge ? "从名册清除（不可撤销）" : "移出群（名册保留停用记录）";
    const effect = member.isActive
      ? "正在执行的任务会继续，结束后移除生效。取消该成员的等待任务，停止派发新任务。"
      : "";
    if (!confirm(`将「${group.name}」中的「${member.displayName}」${action}？\n${effect}保留历史消息、任务和交接记录。`)) return false;
    pending.add(member.id);
    try {
      if (purge) await client.purgeMember(group.id, member.id);
      else await client.removeMember(group.id, member.id);
      return true;
    } finally {
      pending.delete(member.id);
    }
  };
}
