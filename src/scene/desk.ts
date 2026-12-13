import type { Group, GroupState, Member } from "../types";
import { canDecide } from "../chat/queueAccess";
import { findMentions } from "../chat/mentions";
import type { QueueCommand } from "../chat/QueuePanel";
import { dispatchableMember } from "../members/memberForm";

export interface SceneActions {
  groups: Group[];
  switchGroup: (group: Group) => void;
  sender: string | null;
  manager: boolean;
  send: (request: string, recipient: string) => Promise<void>;
  act: (command: QueueCommand) => Promise<void>;
}

export function actorsIn(state: GroupState) {
  return state.members.filter(m => m.groupId === state.group.id && m.isActive &&
    (m.kind === "agent" || m.kind === "chatbot"));
}

export function canSendTo(state: GroupState, id: string, sender?: string | null) {
  return !!sender && !state.group.archived &&
    actorsIn(state).some(m => m.id === id && dispatchableMember(m));
}

/** Bind a new public request to the selected seat. Never re-use a pending run or a chat quote. */
export function sceneRequest(state: GroupState, member: Member, draft: string, sender: string | null) {
  const text = draft.trim();
  if (!text || member.groupId !== state.group.id || !canSendTo(state, member.id, sender)) {
    throw new Error("请选择本群可用的 Agent 并填写任务。");
  }
  const current = actorsIn(state).find(m => m.id === member.id)!;
  const roster = state.members.filter(m => m.groupId === state.group.id);
  if (findMentions(text, roster).some(m => m.id !== member.id)) {
    throw new Error("这里一次只派给一个成员。需要多人协作时请在聊天中发送。");
  }
  return { request: text, recipient: current.id };
}

export function resumableTasks(state: GroupState, member: Member, user: string | null, manager: boolean) {
  if (!canSendTo(state, member.id, user) || member.groupId !== state.group.id) return [];
  return (state.queue?.pending ?? []).filter(item => item.agentMemberId === member.id && item.resumable &&
    !item.conflictKeywords?.length && !item.reviewDecision && canDecide(item, user, manager));
}
