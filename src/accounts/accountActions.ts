import type { MemberProfile, Profile } from "./profile";
import type { HistoryReader } from "./runHistory";

export interface AccountSummary {
  id: string;
  username: string;
  isAdmin: boolean;
  online: boolean;
  isSelf: boolean;
  disabled: boolean;
}

export interface AccountClient extends HistoryReader {
  profile(): Promise<Profile>;
  saveProfile(profile: Profile): Promise<Profile>;
  profiles(groupId: string): Promise<MemberProfile[]>;
  list(): Promise<AccountSummary[]>;
  leave(groupId: string): Promise<null>;
  close(currentPassword: string): Promise<null>;
  remove(id: string, username: string): Promise<null>;
  change(currentPassword: string, newPassword: string): Promise<null>;
  reset(id: string, newPassword: string): Promise<null>;
  logout(id: string): Promise<null>;
  setEnabled(id: string, enabled: boolean): Promise<null>;
}

export type AccountAction =
  | { kind: "change" }
  | { kind: "close" }
  | { kind: "reset" | "logout" | "disable" | "enable" | "delete"; account: AccountSummary };

export class AccountRequestError extends Error {
  readonly status: number;

  constructor(status: number) {
    super("账号操作失败。");
    this.status = status;
  }
}

/** Only a completed operation should clear the form. Never reflect backend text or the submitted values. */
export async function performAccountAction(client: AccountClient, action: AccountAction, data: FormData) {
  if ("account" in action && action.account.isSelf) throw new Error("请使用本人账号的操作。");

  if (action.kind === "close") {
    const current = String(data.get("currentPassword") ?? "");
    if (!current) throw new Error("请输入当前密码。");
    try {
      await client.close(current);
      return "账号已注销。";
    } catch (error) {
      if (error instanceof AccountRequestError) {
        if (error.status === 409) throw new Error("最后一名有效管理员不能注销。", { cause: error });
        if (error.status === 400) throw new Error("请检查当前密码。", { cause: error });
      }
      throw new Error("无法确认注销结果，请刷新后重试。", { cause: error });
    }
  }

  if (action.kind === "delete") {
    const { id, username } = action.account;
    if (data.get("username") !== username) throw new Error("输入的用户名与目标账号不一致。");
    try {
      await client.remove(id, username);
      return "账号已删除。";
    } catch (error) {
      if (error instanceof AccountRequestError && error.status === 404) {
        throw new Error("账号不存在或已删除，请刷新账号。", { cause: error });
      }
      throw new Error("无法确认删除结果，请刷新账号后重试。", { cause: error });
    }
  }

  if (action.kind === "logout") {
    try {
      await client.logout(action.account.id);
      return "已撤销该账号的登录会话。";
    } catch {
      throw new Error("无法确认登出结果，请刷新账号后重试。");
    }
  }

  if (action.kind === "disable" || action.kind === "enable") {
    const enabled = action.kind === "enable";
    if (action.account.disabled !== enabled) throw new Error("账号状态已变化，请刷新账号。");
    try {
      await client.setEnabled(action.account.id, enabled);
      return enabled ? "账号已启用，对方需要重新登录。" : "账号已禁用，登录会话和等待任务已撤销。";
    } catch {
      throw new Error("无法确认账号状态，请刷新账号后重试。");
    }
  }

  if (action.kind !== "change" && action.kind !== "reset") throw new Error("不支持此操作。");
  const current = String(data.get("currentPassword") ?? "");
  const next = String(data.get("newPassword") ?? "");
  if (action.kind === "change" && !current) throw new Error("请输入当前密码。");
  if (!next.trim() || new TextEncoder().encode(next).length < 16) {
    throw new Error("请设置至少 16 个 UTF-8 字节的非空白密码。");
  }
  if (next !== data.get("confirmation")) throw new Error("两次输入的新密码不一致。");
  try {
    if (action.kind === "change") {
      await client.change(current, next);
      return "密码已修改，当前登录仍然有效。";
    }
    await client.reset(action.account.id, next);
    return "密码已重置。需要撤销该账号的登录会话时，请选择强制登出。";
  } catch {
    throw new Error(action.kind === "change"
      ? "未能修改密码，请检查当前密码和网络连接。"
      : "无法确认重置结果，请刷新账号后重试。");
  }
}
