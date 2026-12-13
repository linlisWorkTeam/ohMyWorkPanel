import { blockedRuntime } from "../members/memberForm";
import { RunVersion } from "../workflow/VersionScope";
import { useState, type ReactNode } from "react";
import { PHASE_LABEL } from "../components/uiShared";
import { ButtonGroup, FormField, UiButton } from "../components/ui";
import type { GroupState, RunningTask } from "../types";
import type { QueueCommand } from "./QueuePanel";

type Props = {
  task: RunningTask;
  allowed: boolean;
  onAction: (input: QueueCommand) => Promise<void>;
  state?: GroupState;
  children?: ReactNode;
};

export function runPhase(task: RunningTask, state?: GroupState) {
  const phase = state?.runs.find(run => run.id === task.runId)?.phase;
  return phase ? PHASE_LABEL[phase] ?? phase : "执行中";
}

export function AppendedInstructions({ entries }: { entries?: string[] }) {
  if (!Array.isArray(entries) || !entries.length) return null;
  return (
    <div className="run-appended">
      <strong>已追加指令</strong>
      <ol>{entries.map((text, index) => <li key={index}>{text}</li>)}</ol>
    </div>
  );
}

export function RunControls({ task, state, allowed, onAction, children, warningOnly = false }: Props & { warningOnly?: boolean }) {
  const [editor, setEditor] = useState<"pause" | "append" | null>(null);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const { runId, warningId } = task;
  const decision = state?.reworks?.[runId]?.decision;
  const isolated = state?.isolatedCollaborationRunIds?.includes(runId);
  const goal = state?.queue?.goalRunIds?.includes(runId);
  const showProgress = !decision && !isolated && !goal;
  const retiring = state?.members.some(m => m.id === task.agentMemberId && m.runtimeStatus === "retiring");
  const editable = showProgress && !retiring;
  const canAppend = editable && !state?.members.some(m => m.id === task.agentMemberId && blockedRuntime(m));
  const agent = state?.members.find(member => member.id === task.agentMemberId)?.displayName ?? "Agent";
  const length = Array.from(draft).length;
  const submit = async (input: QueueCommand) => {
    if (!allowed || busy) return;
    setBusy(true);
    setError("");
    try {
      await onAction(input);
      if (input.action === "append") setDraft("");
      if (input.action !== "continue_waiting") setEditor(null);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  };

  const actions = (
    <ButtonGroup align="start">
      {warningId && (
        <UiButton variant="primary" disabled={busy}
          onClick={() => submit({ action: "continue_waiting", runId, warningId })}>继续等待</UiButton>
      )}
      <UiButton variant="danger" disabled={busy} onClick={() => submit({ action: "stop", runId })}>立即停止</UiButton>
      {!warningOnly && !editor && editable && <>
        <UiButton disabled={busy} onClick={() => setEditor("pause")}>暂停任务</UiButton>
        {canAppend && <UiButton disabled={busy} onClick={() => setEditor("append")}>追加指令</UiButton>}
      </>}
    </ButtonGroup>
  );
  const warning = warningId && <div role="alert" className="run-warning">{agent} 已连续 5 分钟没有输出，任务仍在运行。</div>;
  const failure = error && <div role="alert" className="queue-error">{error}</div>;
  if (warningOnly) return (
    <div className="run-silence">
      {warning}
      {allowed && actions}
      {failure}
    </div>
  );
  const back = <UiButton disabled={busy} onClick={() => setEditor(null)}>返回</UiButton>;
  return (
    <section aria-label="正在执行">
      <h3>{agent} · {decision && "管理员决策 · "}{isolated && "跨群协作 · "}{goal && "目标任务 · "}{runPhase(task, state)}</h3>
      {retiring && <p role="status">待移除，当前任务结束后生效。</p>}
      <RunVersion runId={runId} />
      {warning}
      {failure}
      {allowed && actions}
      {allowed && editable && editor === "pause" && <>
        <p>当前不支持原地挂起。暂停将中断当前任务，保留原执行记录，已写入的文件不会回滚。恢复时会新建关联运行，带上原指令和已产生的输出。</p>
        <ButtonGroup>
          {back}
          <UiButton variant="primary" disabled={busy} onClick={() => submit({ action: "pause", runId })}>确认中断</UiButton>
        </ButtonGroup>
      </>}
      {allowed && canAppend && editor === "append" && <>
        <FormField label="追加内容" hint={`本轮结束后，原 Agent 将优先执行追加指令。已输入 ${length}/2000 字。`}>
          <textarea rows={3} value={draft} disabled={busy} aria-invalid={length > 2000}
            onChange={event => setDraft(event.target.value)} />
        </FormField>
        <ButtonGroup>
          {back}
          <UiButton variant="primary" disabled={busy || !draft.trim() || length > 2000}
            onClick={() => submit({ action: "append", runId, instruction: draft.trim() })}>提交追加指令</UiButton>
        </ButtonGroup>
      </>}
      {showProgress && <>
        <AppendedInstructions entries={task.appended} />
        {children}
      </>}
    </section>
  );
}
