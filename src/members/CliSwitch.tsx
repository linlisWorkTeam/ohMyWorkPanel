import { useRef, useState } from "react";
import { FormField, UiButton } from "../components/ui";
import type { Group, Member, TaskRun } from "../types";
import { cliChoices, confirmCliChange, editableCli, hasActiveWork, localCli, memberConfigKey, type SwitchCli } from "./memberCli";
import { unsupportedCliLimit } from "./cliLimits";
import "./cliSwitch.css";

type Props = {
  group: Group;
  member: Member;
  runs: TaskRun[];
  isAdmin: boolean;
  busy?: boolean;
  onSwitchCli?: SwitchCli;
};

export function CliSwitch({ group, member, runs, isAdmin, busy, onSwitchCli }: Props) {
  if (!isAdmin || !onSwitchCli || !editableCli(group, member)) return null;
  return <Chooser key={memberConfigKey(member)} group={group} member={member}
    busy={busy} blocked={hasActiveWork(runs, member)} change={onSwitchCli} />;
}

function Chooser({ group, member, busy, blocked, change }: {
  group: Group;
  member: Member;
  busy?: boolean;
  blocked: boolean;
  change: SwitchCli;
}) {
  const source = member.adapter ?? "";
  const [target, setTarget] = useState(localCli.has(source) ? source : "");
  const [error, setError] = useState("");
  const submitting = useRef(false);
  const disabled = busy || blocked;

  async function submit() {
    if (disabled || submitting.current) return;
    submitting.current = true;
    setError("");
    try {
      await confirmCliChange(group, member, target, question => window.confirm(question), change);
    } catch (reason) {
      const message = reason instanceof Error ? reason.message : String(reason);
      setError(message.includes(unsupportedCliLimit) ? unsupportedCliLimit :
        "未能确认切换结果。请刷新并检查当前 CLI、任务状态和权限，再决定是否重试。");
    } finally {
      submitting.current = false;
    }
  }

  return <section className="cli-switch" aria-label="成员 CLI 设置">
    <FormField label="目标 CLI" hint={blocked ? "该成员有运行中或排队中的任务，处理完后才能切换。" :
      "可以先选择尚未安装的工具。切换后需要重新检测，安装并登录后再使用。"}>
      <select disabled={disabled} value={target} onChange={event => { setTarget(event.target.value); setError(""); }}>
        {!localCli.has(source) && <option value="" disabled>请选择新工具</option>}
        {cliChoices.map(tool => <option key={tool.id} value={tool.id}>{tool.displayName}</option>)}
      </select>
    </FormField>
    {source !== "codex" && <small>当前工具请使用 CLI 原生登录。</small>}
    <UiButton type="button" disabled={disabled || !target || target === source} onClick={submit}>切换 CLI</UiButton>
    {error && <p role="alert">{error}</p>}
  </section>;
}
