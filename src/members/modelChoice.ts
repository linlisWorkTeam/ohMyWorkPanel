import type { Group, Member } from "../types";
import { modelsForAdapter } from "../agents/agentModels";
import { isBuiltinAgent } from "../agents/adaptersCatalog";
import { availableMember } from "./memberForm";

export type ModelChoice = { expectedAdapter: string; expectedModel: string | null; model: string | null };
export type ChangeModel = (member: Member, value: string) => Promise<void>;

export function supportsCliModel(adapter: Member["adapter"] | undefined) {
  return isBuiltinAgent(adapter) && adapter !== "dsh" && adapter !== "mock";
}

export function editableModel(group: Group, member: Member) {
  return !group.archived && !group.isSystem && group.id === member.groupId && !member.systemLocked &&
    !member.invitePending && availableMember(member) && !!member.adapter &&
    (member.kind === "chatbot" || (member.kind === "agent" && supportsCliModel(member.adapter)));
}

export function displayedModel(raw: string | null | undefined): string {
  const model = raw?.trim() ?? "";
  return model === "default" ? "" : model;
}

export function modelSuggestions(adapter: Member["adapter"]) {
  return [...new Set(modelsForAdapter(adapter).filter(model => typeof model === "string" && displayedModel(model)))];
}

export function normalizedModel(raw: string | null) {
  if (raw === null) return null;
  if (typeof raw !== "string" || /\p{Cc}/u.test(raw)) throw new Error("模型名称不能包含控制字符。");
  const model = displayedModel(raw);
  if (model.startsWith("-") || new TextEncoder().encode(model).length > 512) {
    throw new Error("模型名称不能以 - 开头，最多 512 字节。");
  }
  return model || null;
}

export function modelInput(member: Member, raw: string): ModelChoice {
  if (!member.adapter) throw new Error("缺少当前工具。");
  return { expectedAdapter: member.adapter, expectedModel: member.model ?? null, model: normalizedModel(raw) };
}

export function sameModelSource(current: Member, source: Member) {
  return current.id === source.id && current.groupId === source.groupId && current.kind === source.kind &&
    current.adapter === source.adapter && (current.model ?? null) === (source.model ?? null);
}

// Late saves must not undo a different tool, a newer model or unrelated profile edits.
export function applyModelChoice(current: Member, source: Member, updated: Member): Member {
  if (!availableMember(current) || !sameModelSource(current, source)) return current;
  return { ...current, model: updated.model };
}

export function modelChoiceClient(write: (groupId: string, memberId: string, input: ModelChoice) => Promise<Member>) {
  return {
    async setMemberModelChoice(groupId: string, memberId: string, input: ModelChoice) {
      const { expectedAdapter, expectedModel } = input;
      if (!expectedAdapter || (expectedModel !== null && typeof expectedModel !== "string")) {
        throw new Error("请先确认成员的工具和原模型。");
      }
      const model = normalizedModel(input.model);
      const saved = await write(groupId, memberId, { expectedAdapter, expectedModel, model });
      if (saved.groupId !== groupId || saved.id !== memberId || saved.adapter !== expectedAdapter ||
          (saved.model ?? null) !== model) throw new Error("未能确认保存结果，请刷新后检查模型。");
      return saved;
    },
  };
}

export function desktopModelChoice(invoke: typeof import("@tauri-apps/api/core").invoke) {
  return modelChoiceClient((groupId, memberId, input) =>
    invoke<Member>("set_member_model_choice", { groupId, memberId, input }));
}
