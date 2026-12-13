import { permissionSession, type ReadPermission } from "./permissionSession";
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

export function panelToolSession(member: Member, read: ReadPermission<PanelTools>) {
  return permissionSession<PanelTools, PanelToolInput>(member, read, {
    validate: checkedPanelTools,
    prepare: (next, expected) => ({ ...next, expected }),
    matches: (saved, next) => fields.every(key => saved[key] === next[key]),
    conflict: panelToolsChanged,
  });
}

export function desktopPanelTools(invoke: typeof import("@tauri-apps/api/core").invoke) {
  return {
    getMemberPanelTools: async (groupId: string, memberId: string) =>
      checkedPanelTools(await invoke<PanelTools>("get_member_panel_tools", { groupId, memberId })),
    setMemberPanelTools: async (groupId: string, memberId: string, input: PanelToolInput) =>
      checkedPanelTools(await invoke<PanelTools>("set_member_panel_tools", { groupId, memberId, input: checkedPanelToolInput(input) })),
  };
}
