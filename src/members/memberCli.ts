import { FALLBACK_CLI_ADAPTERS } from "../agents/adaptersCatalog";
import type { Group, Member, TaskRun } from "../types";
import { availableMember } from "./memberForm";

export type CliChange = { expectedAdapter: string; adapter: string };
export type CliSetting = { expectedAdapter: string; field: "model" | "apiKey"; value: string | null };
export type SwitchCli = (member: Member, input: CliChange) => Promise<void>;

// Match groups::team::is_project_cli, independent of which tools happen to be installed.
export const localCli = new Set(["codex", "claude-code", "cursor", "opencode", "dsh"]);
export const cliChoices = FALLBACK_CLI_ADAPTERS.filter(tool => localCli.has(tool.id));
export function isLocalAgent(member: Member): member is Member & { adapter: string } {
  return member.kind === "agent" && (member.adapter === "openclaw" || localCli.has(member.adapter ?? ""));
}

export function acceptsMemberKey(member: Member) {
  return member.kind === "chatbot" || (member.kind === "agent" && member.adapter === "codex");
}

export function editableCli(group: Group, member: Member) {
  return isLocalAgent(member) && group.id === member.groupId && !group.archived && !group.isSystem &&
    !member.systemLocked && !member.invitePending && availableMember(member);
}

export function hasActiveWork(runs: TaskRun[], member: Member) {
  return runs.some(run => run.agentMemberId === member.id && (run.status === "queued" || run.status === "running"));
}

// React remounts drafts and open context menus when their source CLI changes.
export function memberConfigKey(member: Member) {
  return JSON.stringify([member.groupId, member.id, member.adapter]);
}

export async function confirmCliChange(group: Group, member: Member, adapter: string,
  confirm: (question: string) => boolean, submit: SwitchCli) {
  if (!editableCli(group, member) || !member.adapter || !localCli.has(adapter) || member.adapter === adapter) return;
  const question = [
    `将「${group.name}」中「${member.displayName}」的 CLI 从 ${member.adapter} 切换为 ${adapter}？`,
    "将清除该成员所有版本的旧会话、成员级密钥、接口地址、模型、推理强度和启动路径。切回原工具也无法恢复。",
    "在 Codex、Claude Code、Cursor 之间切换会保留原生限制。切换到其他工具前须先手动解除已启用的限制。",
    "保留角色、工作区和历史，不修改本机共享登录文件。切换后需要重新检测。",
  ].join("\n");
  if (confirm(question)) await submit(member, { expectedAdapter: member.adapter, adapter });
}

export function createMemberWriter(setBusy: (ids: ReadonlySet<string>) => void) {
  const pending = new Set<string>();
  async function exclusive<T>(member: Member, save: () => Promise<T>): Promise<T> {
    if (pending.has(member.id)) throw new Error("成员配置正在更新，请稍后再试。");
    pending.add(member.id);
    setBusy(new Set(pending));
    try {
      return await save();
    } finally {
      pending.delete(member.id);
      setBusy(new Set(pending));
    }
  }

  function write(member: Member, target: Member["adapter"], save: () => Promise<Member>) {
    return exclusive(member, async () => {
      const changed = await save();
      if (changed.groupId !== member.groupId || changed.id !== member.id || changed.adapter !== target) {
        throw new Error("成员或适配器已变化，请刷新后重试。");
      }
      return changed;
    });
  }

  return Object.assign(write, { exclusive });
}

export function applyMemberConfig(current: Member, source: Member, updated: Member) {
  if (current.id !== source.id || current.groupId !== source.groupId || current.adapter !== source.adapter ||
      !availableMember(current)) return current;
  return {
    ...current, adapter: updated.adapter, model: updated.model, apiKeySet: updated.apiKeySet, apiUrl: updated.apiUrl,
    executablePath: updated.executablePath, runtimeStatus: updated.runtimeStatus, warmStatus: updated.warmStatus,
  };
}

export function cliChangeInput({ expectedAdapter, adapter }: CliChange): CliChange {
  if ((!localCli.has(expectedAdapter) && expectedAdapter !== "openclaw") || !localCli.has(adapter)) {
    throw new Error("请选择受支持的本地 CLI。");
  }
  return { expectedAdapter, adapter };
}

export function cliSettingInput({ expectedAdapter, field, value }: CliSetting): CliSetting {
  if ((!localCli.has(expectedAdapter) && expectedAdapter !== "openclaw") || (field !== "model" && field !== "apiKey")) {
    throw new Error("不支持此 CLI 设置。");
  }
  if (field === "apiKey" && expectedAdapter !== "codex") throw new Error("请使用该 CLI 的原生登录。");
  if (value && /\p{Cc}/u.test(value)) throw new Error("配置不能包含控制字符。");
  if (field === "model" && value && (value.trimStart().startsWith("-") || new TextEncoder().encode(value.trim()).length > 512)) {
    throw new Error("模型名称不能以 - 开头，最多 512 字节。");
  }
  return { expectedAdapter, field, value };
}

export function desktopMemberCli(invoke: typeof import("@tauri-apps/api/core").invoke) {
  return {
    switchMemberCli: async (groupId: string, memberId: string, input: CliChange) =>
      invoke<Member>("switch_member_cli", { groupId, memberId, input: cliChangeInput(input) }),
    setMemberCliSetting: async (groupId: string, memberId: string, input: CliSetting) =>
      invoke<Member>("set_member_cli_setting", { groupId, memberId, input: cliSettingInput(input) }),
  };
}
