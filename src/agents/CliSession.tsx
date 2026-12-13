import type { Member, TaskRun } from "../types";
import { CONNECTER_REMOTE_ADAPTER } from "./adaptersCatalog";
import "./cliSession.css";

const labels = {
  new: ["已新建", "已建立本次普通会话。"],
  resumed: ["已复用", "已接续本群同一成员、同一版本的普通会话。"],
  rebuilt: ["失效后已重建", "旧会话已失效，本次使用新会话执行。"],
  unavailable: ["无法复用", "未取得可信的会话标识，或当前 CLI 不支持复用。"],
  isolated: ["独立执行", "本次使用独立上下文，不覆盖普通会话。"],
} as const;

// Report what happened in this run. A member's current adapter or workspace
// cannot tell us whether an older invocation actually resumed a CLI session.
export function CliSessionStatus({ state, detail }: { state: TaskRun["cliSession"]; detail: boolean }) {
  if (typeof state !== "string" || !Object.hasOwn(labels, state)) return null;
  const [label, explanation] = labels[state];
  return (
    <div role="note" aria-label="CLI 会话状态" className="cli-session-status">
      <span>CLI 会话 · {label}</span>
      {(detail || state === "unavailable") && <span>{explanation}</span>}
    </div>
  );
}

export function CliSessionHint({ member }: { member: Pick<Member, "kind" | "adapter"> }) {
  const { adapter, kind } = member;
  if (kind !== "agent" || !adapter || adapter === "mock" || adapter === CONNECTER_REMOTE_ADAPTER.id ||
      adapter.startsWith("chatbot-")) return null;
  return (
    <div className="cli-session-hint">
      支持复用的 CLI 在本群按成员和版本保存普通会话。仅修改模型或角色会保留会话。
      更换工作区或 CLI（包括可执行文件路径）会使该成员所有版本的旧会话失效。
    </div>
  );
}

export function CliWorkspaceHint({ scope }: { scope: "group" | "member" }) {
  return (
    <div className="cli-session-hint">
      {scope === "group" ? "更换群工作区后，本群所有版本" : "更换成员工作区后，该成员所有版本"}
      的 CLI 会话失效，切回原目录也不会恢复。
    </div>
  );
}
