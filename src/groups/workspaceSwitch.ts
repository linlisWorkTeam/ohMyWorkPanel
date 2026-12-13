import type { Group } from "../types";
import { selectable } from "./ServerPathPicker";

type Update = (groupId: string, path: string) => Promise<Group>;
export type RefreshWorkspace = (groupId: string) => Promise<void>;

export function switchableProject(group: Group) {
  return group.groupKind === "project" && !group.isSystem && !group.archived;
}

export async function switchWorkspace(update: Update, group: Group, path: string, refresh: RefreshWorkspace) {
  const next = path.trim();
  if (!switchableProject(group)) throw new Error("本群不能切换工作目录。");
  if (!selectable(next)) throw new Error("请输入有效的绝对路径，不能使用根目录。");
  if (next === group.workspacePath) return "unchanged";
  const result = await update(group.id, next);
  if (result.id !== group.id || !result.workspacePath) throw new Error("未能核对切换结果，请刷新群资料。");
  // The server resolves aliases and rebases every member. A group-only patch
  // cannot safely infer the resulting per-agent paths.
  try {
    await refresh(group.id);
  } catch {
    return "refresh-needed";
  }
  return result.workspacePath === group.workspacePath ? "unchanged" : "changed";
}
