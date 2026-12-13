import { CONNECTER_REMOTE_ADAPTER } from "../agents/adaptersCatalog";
import type { Group, Member } from "../types";
import { isLocalAgent } from "./memberCli";
import { availableMember } from "./memberForm";

export const panelToolLabels = {
  contextLookup: "项目上下文检索",
  gitActions: "面板 Git 操作",
  crossGroup: "跨群协作",
} as const;
export type PanelTools = Record<keyof typeof panelToolLabels, boolean>;
export type PanelToolInput = PanelTools & { expected: PanelTools };
export type SetPanelTools = (member: Member, input: PanelToolInput) => Promise<PanelTools>;
const fields = Object.keys(panelToolLabels) as (keyof PanelTools)[];

export function editablePanelTools(group: Group, member: Member) {
  return !group.isSystem && !group.archived && group.id === member.groupId && !member.invitePending &&
    !member.systemLocked && availableMember(member) && member.adapter !== CONNECTER_REMOTE_ADAPTER.id &&
    (member.kind === "chatbot" || isLocalAgent(member));
}

export function checkedPanelTools(value: PanelTools, member?: Member): PanelTools {
  if (!value || Object.keys(value).length !== fields.length ||
      !fields.every(key => Object.hasOwn(value, key) && typeof value[key] === "boolean") ||
      (member?.kind === "chatbot" && value.gitActions)) {
    throw new Error("面板工具权限无效。");
  }
  return { contextLookup: value.contextLookup, gitActions: value.gitActions, crossGroup: value.crossGroup };
}

export function checkedPanelToolInput({ expected, ...next }: PanelToolInput, member?: Member): PanelToolInput {
  return { ...checkedPanelTools(next, member), expected: checkedPanelTools(expected, member) };
}

export const panelToolsChanged = "面板工具权限已变更，请刷新后重新确认。";

type ReadTools = (groupId: string, memberId: string) => Promise<PanelTools>;

// A write consumes one successful read. Failures or a cancelled selection require a fresh read.
export function panelToolSession(member: Member, read: ReadTools) {
  let revision = 0;
  let snapshot: PanelTools | undefined;
  function cancel() {
    ++revision;
    snapshot = undefined;
  }
  async function open() {
    cancel();
    const request = revision;
    try {
      const result = await read(member.groupId, member.id);
      if (request !== revision) return null;
      snapshot = checkedPanelTools(result, member);
      return { ...snapshot };
    } catch (error) {
      if (request !== revision) return null;
      throw error;
    }
  }
  async function save(input: PanelTools, update: SetPanelTools) {
    if (!snapshot) throw new Error("请先读取面板工具权限。");
    const expected = snapshot;
    snapshot = undefined;
    const request = revision;
    const next = checkedPanelTools(input, member);
    try {
      const response = await update(member, { ...next, expected });
      if (request !== revision) return false;
      const saved = checkedPanelTools(response, member);
      if (!fields.every(key => saved[key] === next[key])) throw new Error("无法确认面板工具权限。");
      return true;
    } catch (error) {
      if (request !== revision) return false;
      if ((error instanceof Error ? error.message : error) === panelToolsChanged) return "conflict" as const;
      throw error;
    }
  }
  return { open, cancel, save };
}

export function desktopPanelTools(invoke: typeof import("@tauri-apps/api/core").invoke) {
  return {
    getMemberPanelTools: async (groupId: string, memberId: string) =>
      checkedPanelTools(await invoke<PanelTools>("get_member_panel_tools", { groupId, memberId })),
    setMemberPanelTools: async (groupId: string, memberId: string, input: PanelToolInput) =>
      checkedPanelTools(await invoke<PanelTools>("set_member_panel_tools", { groupId, memberId, input: checkedPanelToolInput(input) })),
  };
}
