import type { Group, Member } from "../types";
import { editableCli } from "./memberCli";
import { permissionSession, type ReadPermission, type WritePermission } from "./permissionSession";

export const cliLimitModes = new Map([
  ["codex", "Codex 使用只读沙箱。"],
  ["claude-code", "Claude Code 的内置工具仅限 Read、Glob、Grep。"],
  ["cursor", "Cursor 使用 Ask 模式。"],
]);
export const cliLimitsChanged = "成员的 CLI 限制已变更，请刷新后重新确认。";
export const unsupportedCliLimit = "目标 CLI 不支持当前限制，请先明确解除 CLI 限制。";

export type CliLimits = { memberId: string; adapter: string; restricted: boolean };
type Input = { expectedAdapter: string; expectedRestricted: boolean; restricted: boolean };
export type SetCliLimits = WritePermission<CliLimits, Input>;

export function editableCliLimits(group: Group, member: Member) {
  return editableCli(group, member) && cliLimitModes.has(member.adapter ?? "");
}

function checked(value: CliLimits, id: string, adapter?: string): CliLimits {
  if (value?.memberId !== id || !cliLimitModes.has(value.adapter) || typeof value.restricted !== "boolean" ||
      (adapter !== undefined && value.adapter !== adapter)) {
    throw new Error("成员或原生限制已变更，请刷新后确认。");
  }
  return { memberId: id, adapter: value.adapter, restricted: value.restricted };
}

export function cliLimitSession(member: Member, read: ReadPermission<CliLimits>) {
  return permissionSession<CliLimits, Input>(member, read, {
    validate: value => checked(value, member.id, member.adapter ?? ""),
    prepare: (next, expected) => ({
      expectedAdapter: expected.adapter, expectedRestricted: expected.restricted, restricted: next.restricted,
    }),
    matches: (saved, next) => saved.restricted === next.restricted,
    conflict: cliLimitsChanged,
  });
}

export function cliLimitsClient(transport: {
  get: ReadPermission<CliLimits>;
  set: (groupId: string, memberId: string, input: Input) => Promise<CliLimits>;
}) {
  return {
    getMemberCliLimits: async (groupId: string, memberId: string) =>
      checked(await transport.get(groupId, memberId), memberId),
    setMemberCliLimits: async (groupId: string, memberId: string, input: Input) => {
      const { expectedAdapter, expectedRestricted, restricted } = input;
      if (!cliLimitModes.has(expectedAdapter) || typeof expectedRestricted !== "boolean" || typeof restricted !== "boolean") {
        throw new Error("CLI 限制设置无效。");
      }
      const saved = await transport.set(groupId, memberId, { expectedAdapter, expectedRestricted, restricted });
      return checked(saved, memberId, expectedAdapter);
    },
  };
}

export function desktopCliLimits(invoke: typeof import("@tauri-apps/api/core").invoke) {
  return cliLimitsClient({
    get: (groupId, memberId) => invoke<CliLimits>("get_member_cli_limits", { groupId, memberId }),
    set: (groupId, memberId, input) => invoke<CliLimits>("set_member_cli_limits", { groupId, memberId, input }),
  });
}
