import type { Member } from "../types";

export const effortLevels = { low: "低", medium: "中", high: "高" } as const;
export type Effort = keyof typeof effortLevels | null;
export type EffortInput = { expectedAdapter: string; effort: Effort };
type Result = { memberId: string; adapter: string; effort: Effort };
export type SetEffort = (member: Member, input: EffortInput) => Promise<Result>;

export function supportsEffort(adapter: Member["adapter"]): adapter is "codex" | "claude-code" | "opencode" {
  return adapter === "codex" || adapter === "claude-code" || adapter === "opencode";
}

export function clearOnly(member: Member) {
  if (member.adapter !== "opencode") return false;
  const model = member.model ?? "";
  const parts = model.split("/");
  return parts.length < 2 || parts.some(part => !part) || model.startsWith("-") || /[#\s\p{Cc}]/u.test(model);
}

function checkedInput({ expectedAdapter, effort }: EffortInput): EffortInput {
  if (!supportsEffort(expectedAdapter) || !(effort === null || (typeof effort === "string" && Object.hasOwn(effortLevels, effort)))) {
    throw new Error("请检查工具和推理强度。");
  }
  return { expectedAdapter, effort };
}

export function effortInput(member: Member, effort: Effort): EffortInput {
  if (effort !== null && clearOnly(member)) throw new Error("OpenCode 需要指定 provider/model。");
  return checkedInput({ expectedAdapter: member.adapter ?? "", effort });
}

function checkedResult(memberId: string, result: Result): Result {
  if (result.memberId !== memberId) throw new Error("成员已变化。");
  const { expectedAdapter: adapter, effort } = checkedInput({ expectedAdapter: result.adapter, effort: result.effort });
  return { memberId, adapter, effort };
}

export function effortClient(client: {
  get(groupId: string, memberId: string): Promise<Result>;
  set(groupId: string, memberId: string, input: EffortInput): Promise<Result>;
}) {
  return {
    async getMemberEffort(groupId: string, memberId: string) {
      return checkedResult(memberId, await client.get(groupId, memberId));
    },
    async setMemberEffort(groupId: string, memberId: string, input: EffortInput) {
      const result = checkedResult(memberId, await client.set(groupId, memberId, checkedInput(input)));
      if (result.adapter !== input.expectedAdapter || result.effort !== input.effort) throw new Error("推理强度未确认。");
      return result;
    },
  };
}

export async function readEffort(client: ReturnType<typeof effortClient>, member: Member): Promise<Effort> {
  const result = await client.getMemberEffort(member.groupId, member.id);
  if (result.adapter !== member.adapter) throw new Error("成员的 CLI 已切换。");
  return result.effort;
}

export function desktopEffort(invoke: typeof import("@tauri-apps/api/core").invoke) {
  return effortClient({
    get: (groupId, memberId) => invoke("get_member_effort", { groupId, memberId }),
    set: (groupId, memberId, input) => invoke("set_member_effort", { groupId, memberId, input }),
  });
}

export async function resetEffort(member: Member, confirm: (question: string) => boolean, save: SetEffort) {
  const input = effortInput(member, null);
  if (!confirm(`未能读取当前值。将「${member.displayName}」的 ${member.adapter} 推理强度重置为默认？原设置会被清除。`)) {
    return false;
  }
  await save(member, input);
  return true;
}
