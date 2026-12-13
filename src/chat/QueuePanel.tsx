import { availableMember, dispatchableMember, blockedRuntime } from "../members/memberForm";
import { RunVersion } from "../workflow/VersionScope";
import { useRef, useState } from "react";
import { Badge, ButtonGroup, FormField, UiButton } from "../components/ui";
import type { AgentGitItem, GroupState, Member, QueueAction, QueueItem } from "../types";
import { useGroupRules } from "../groups/groupRules";
import { displayReply, splitReply } from "./chatUi";
import { canDecide, moveWaiting, waitingPriority } from "./queueAccess";
import { AppendedInstructions, RunControls } from "./RunControls";
import type { GitActions } from "./useAgentGitActions";
import { RunProgress } from "./RunProgress";
import { CollaborationQueue } from "./CollaborationQueue";
import { priorityNames } from "./Collaboration";
import { GitApproval } from "./GitApproval";

export type QueueCommand = Omit<QueueAction, "groupId"> | { action: "stop"; runId: string };

export type QueueProps = {
  state?: GroupState;
  git?: GitActions;
  queue: NonNullable<GroupState["queue"]>;
  members: Member[];
  manager: boolean;
  creator?: boolean;
  viewerId: string | null;
  onAction: (action: QueueCommand) => Promise<void>;
};

export default function QueuePanel(props: QueueProps) {
  // For unlinked platform admins the chat sender falls back to the owner.
  // Only the authenticated rules response can grant a one-time override.
  const checkOwner = props.manager && props.queue.pending.some(item => item.conflictKeywords?.length);
  const { rules, error, retry } = useGroupRules(checkOwner ? props.state?.group.id : undefined);
  return <>
    {error && <div role="alert">{error} <UiButton onClick={retry}>重新加载</UiButton></div>}
    <QueueBoard {...props} creator={rules?.canEdit} />
  </>;
}

const gitNames = {
  status: "查看状态", diff: "查看差异", log: "查看提交历史", branch: "创建本地分支", commit: "提交暂存内容",
  push: "推送到远端", merge: "合并本地分支",
};
const gitStatuses = {
  queued: "等待执行", running: "执行中", completed: "已完成", failed: "操作失败", skipped: "已跳过",
  awaitingApproval: "待审批", rejected: "已拒绝",
};
const needsApproval = (item: AgentGitItem) => item.action === "push" || item.action === "merge";

function GitActionList({ git, name, manager, state }: {
  git: GitActions; name: (id: string) => string; manager: boolean; state?: GroupState;
}) {
  const items = git.view?.items ?? [];
  const mayDecide = manager && git.view?.canManage === true;
  const history = (item: AgentGitItem) => ["completed", "skipped", "rejected"].includes(item.status);
  const past = items.filter(history);
  const row = (item: AgentGitItem) => (
    <article className="queue-task" key={item.id}>
      <div className="queue-task-title">
        <strong>{name(item.agentMemberId)} · {gitNames[item.action]}</strong>
        <Badge>{gitStatuses[item.status]}</Badge>
      </div>
      {item.status === "awaitingApproval" && mayDecide && needsApproval(item) &&
        <GitApproval item={item} git={git} state={state} name={name} />}
      {item.status === "failed" && <>
        {(mayDecide || !needsApproval(item)) && <p className="queue-error">{item.reason}</p>}
        {mayDecide && <>
          {item.canRetry && needsApproval(item) && <p>重试后需要重新审批，请核对新的提交和目标。</p>}
          {!item.canRetry && <p>此操作不可重试，请先核对仓库。跳过不会回滚已写入的修改。</p>}
          <ButtonGroup>
            {item.canRetry && <UiButton variant="primary" onClick={() => void git.update(item.id, "retry")}>重试操作</UiButton>}
            <UiButton onClick={() => void git.update(item.id, "skip")}>跳过操作</UiButton>
          </ButtonGroup>
        </>}
      </>}
    </article>
  );
  return (
    <section aria-label="Agent Git 操作" aria-busy={git.busy}>
      <div className="queue-task-title">
        <h3>Agent Git 操作</h3>
        <UiButton disabled={git.busy} onClick={() => void git.update()}>刷新 Git 操作</UiButton>
      </div>
      {git.busy && <p role="status">正在更新 Git 操作…</p>}
      {git.error && <p className="queue-error" role="alert">{git.error}</p>}
      {items.some(item => item.status === "failed" || item.status === "awaitingApproval") &&
        <p>队列已暂停，等待群创建者或平台管理员处理。</p>}
      {items[0]?.status === "rejected" && (
        <p role="status">最近的{gitNames[items[0].action]}请求已拒绝，本次不会执行。后续请求需要单独审批。</p>
      )}
      {items.filter(item => !history(item)).map(row)}
      {!!past.length && <details className="queue-git-history">
        <summary>操作历史 · {past.length}</summary>
        {past.map(row)}
      </details>}
    </section>
  );
}

type Editor = { mode: "append" | "agent" | "edit" | "terminate" | "clear"; runId?: string; value: string };

export function QueueBoard({ state, git, queue: { pending, waiting, running, goalRunIds }, members, manager, creator, viewerId, onAction }: QueueProps) {
  const [editor, setEditor] = useState<Editor | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const drag = useRef<string | null>(null);
  const name = (id: string) => members.find(m => m.id === id)?.displayName ?? "已移除成员";
  const unavailable = (item: QueueItem) => members.some(member =>
    member.id === item.agentMemberId && !availableMember(member));
  const offline = (item: QueueItem) => {
    const worker = members.find(member => member.id === item.agentMemberId);
    return worker && blockedRuntime(worker);
  };
  const agents = members.filter(member =>
    dispatchableMember(member) && !member.systemLocked && (member.kind === "agent" || member.kind === "chatbot"),
  );

  const submit = async (input: Omit<QueueAction, "groupId">) => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await onAction(input);
      setEditor(null);
    } catch (reason) {
      setError(input.action.startsWith("collab_")
        ? "协作决定未能确认，请刷新页面并核对最新状态。"
        : reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  };

  const move = (from: string, to: string) => {
    const order = moveWaiting(waiting, from, to);
    if (order) void submit({ action: "reorder", order });
  };

  const isolated = (item: QueueItem) => state?.isolatedCollaborationRunIds?.includes(item.runId);
  const controls = (item: QueueItem, failed: boolean) => {
    if (unavailable(item) || !canDecide(item, viewerId, manager)) return null;
    const { runId } = item;
    const blocked = offline(item);
    if (blocked && !failed && !item.conflictKeywords?.length) {
      return <UiButton onClick={() => submit({ action: "cancel", runId })}>取消任务</UiButton>;
    }
    if (item.reviewDecision || isolated(item) || goalRunIds?.includes(runId)) return failed ? null : (
      <ButtonGroup align="start">
        <UiButton onClick={() => submit({ action: "cancel", runId })}>取消任务</UiButton>
      </ButtonGroup>
    );
    const { prefix, body } = splitReply(item.instruction);
    const begin = (mode: Editor["mode"]) => setEditor({ mode, runId, value: mode === "edit" ? body : "" });
    if (item.conflictKeywords?.length) {
      if (blocked) return <UiButton onClick={() => submit({ action: "cancel_conflict", runId })}>取消任务</UiButton>;
      if (editor?.runId === runId && editor.mode === "edit") return <>
        <FormField label="修改后的指令">
          <textarea rows={3} value={editor.value} onChange={event => setEditor({ ...editor, value: event.target.value })} />
        </FormField>
        <ButtonGroup>
          <UiButton onClick={() => setEditor(null)}>返回</UiButton>
          <UiButton variant="primary" disabled={!editor.value.trim()} onClick={() => submit({
            runId, action: "revise_conflict", instruction: prefix + editor.value.trim(),
          })}>重新判断</UiButton>
        </ButtonGroup>
      </>;
      return (
        <ButtonGroup align="start">
          <UiButton variant="primary" onClick={() => begin("edit")}>修改指令</UiButton>
          <UiButton onClick={() => submit({ action: "cancel_conflict", runId })}>取消任务</UiButton>
          {creator && <UiButton onClick={() => submit({ action: "allow_conflict", runId })}>仅放行本次</UiButton>}
        </ButtonGroup>
      );
    }
    const administratorOnly = item.waveStage === "plan" || item.waveStage === "check" || item.waveStage === "precheck";
    const alternatives = agents.filter(agent => agent.id !== item.agentMemberId);
    if (editor?.runId !== runId || (administratorOnly && editor.mode === "agent") ||
        (blocked && editor.mode !== "agent" && editor.mode !== "terminate")) return (
      <ButtonGroup align="start">
        {failed ? <>
          {blocked ? (
            !administratorOnly && !item.resumable && <UiButton disabled={!alternatives.length} onClick={() => begin("agent")}>更换 Agent</UiButton>
          ) : item.resumable ? (
            <UiButton variant="primary" onClick={() => submit({ action: "resume", runId })}>恢复执行</UiButton>
          ) : <>
            <UiButton variant="primary" onClick={() => submit({ action: "retry", runId })}>直接重试</UiButton>
            <UiButton onClick={() => begin("append")}>补充指令后重试</UiButton>
            {!administratorOnly && <UiButton disabled={!alternatives.length} onClick={() => begin("agent")}>更换 Agent</UiButton>}
          </>}
          <UiButton onClick={() => submit({ action: "skip", runId })}>跳过</UiButton>
          <UiButton onClick={() => begin("terminate")}>终止本次需求</UiButton>
        </> : <>
          <UiButton onClick={() => begin("edit")}>修改指令</UiButton>
          <UiButton onClick={() => submit({ action: "cancel", runId })}>取消任务</UiButton>
        </>}
      </ButtonGroup>
    );

    const { mode, value } = editor;
    const cancel = <UiButton onClick={() => setEditor(null)}>返回</UiButton>;
    if (mode === "terminate") return <>
      <p>终止这条需求及其后续任务，保留其他独立需求。</p>
      <ButtonGroup>{cancel}<UiButton variant="danger" onClick={() => submit({ action: "terminate", runId })}>确认终止</UiButton></ButtonGroup>
    </>;
    const update = (value: string) => setEditor({ ...editor, value });
    return <>
      {mode === "agent" ? (
        <FormField label="改用 Agent">
          <select value={value} onChange={event => update(event.target.value)}>
            <option value="">选择新执行者</option>
            {alternatives.map(agent => <option key={agent.id} value={agent.id}>{agent.displayName}</option>)}
          </select>
        </FormField>
      ) : (
        <FormField label={mode === "edit" ? "等待指令" : "补充指令"}>
          <textarea rows={3} value={value} onChange={event => update(event.target.value)} />
        </FormField>
      )}
      <ButtonGroup>
        {cancel}
        <UiButton variant="primary" disabled={!value.trim() || (mode === "agent" && !alternatives.some(m => m.id === value))} onClick={() => submit({
          runId, action: mode === "edit" ? "edit" : "retry",
          ...(mode === "agent" ? { agentMemberId: value } : { instruction: (mode === "edit" ? prefix : "") + value.trim() }),
        })}>{mode === "edit" ? "保存指令" : "确认重试"}</UiButton>
      </ButtonGroup>
    </>;
  };

  const row = (item: QueueItem, index: number, failed: boolean) => {
    const { runId, priority } = item;
    const sortable = !unavailable(item) && !failed && manager && !busy;
    const collaboration = isolated(item);
    const goal = goalRunIds?.includes(runId);
    const tier = item.collaborationPriority ?? item.goalPriority;
    const priorityName = tier && Object.hasOwn(priorityNames, tier) ? priorityNames[tier] : "";
    const samePriority = (other?: QueueItem) => other && waitingPriority(item) === waitingPriority(other);
    const above = waiting[index - 1];
    const below = waiting[index + 1];
    return (
      <article key={runId} className="queue-task"
        onDragOver={event => {
          if (sortable && drag.current && waiting.some(q => q.runId === drag.current && samePriority(q))) {
            event.preventDefault();
          }
        }}
        onDrop={event => {
          if (!sortable || !drag.current) return;
          event.preventDefault();
          move(drag.current, runId);
          drag.current = null;
        }}
      >
        <div className="queue-task-title">
          <strong>{index + 1}. {name(item.agentMemberId)}</strong>
          <span>{name(item.requesterMemberId)} 发起</span>
          {priority && <Badge tone="accent">手动插队</Badge>}
          {goal && <Badge tone="accent">目标任务{priorityName && " · " + priorityName}</Badge>}
          {collaboration && <Badge tone="accent">跨群协作{priorityName && " · " + priorityName}</Badge>}
          {item.reviewDecision && <Badge tone="accent">管理员决策</Badge>}
          {item.waveStage && <Badge tone="accent">{item.waveStage === "plan" ? "管理员规划" :
            item.waveStage === "check" ? "管理员验收" : item.waveStage === "precheck" ? "版本预验收" : "Wave 任务"}</Badge>}
          {item.reviewRework && <Badge tone="accent">自动返工</Badge>}
          {sortable && waiting.length > 1 && (
            <span draggable className="queue-handle" onDragStart={event => {
              drag.current = runId;
              event.dataTransfer.effectAllowed = "move";
              event.dataTransfer.setData("text/plain", "任务排序");
            }} onDragEnd={() => { drag.current = null; }}>拖动排序</span>
          )}
        </div>
        <RunVersion runId={runId} />
        {!collaboration && !goal && <>
          {!item.reviewDecision && <p>{displayReply(item.instruction, () => undefined)}</p>}
          {!!item.conflictKeywords?.length && <>
            <p className="queue-error">命中冲突关键词 · {item.conflictKeywords.join("、")}</p>
            <p>修改后将按当前群规则重新判断。仅群创建者可放行本次任务。</p>
          </>}
          {!item.reviewDecision && !!item.error && !item.conflictKeywords?.length && <p className="queue-error">{item.error}</p>}
          {item.resumable && <p>任务已中断。恢复时会保留原记录，新建关联运行并带上原指令和已产生的输出。已写入的文件不会回滚。</p>}
          {!item.reviewDecision && <AppendedInstructions entries={item.appended} />}
        </>}
        {offline(item) && <p className="queue-error">{offline(item)?.notice}</p>}
        {controls(item, failed)}
        {manager && !failed && !unavailable(item) && (
          <ButtonGroup align="start">
            {!offline(item) && <UiButton variant="primary" onClick={() => submit({ action: "jump", runId })}>插队</UiButton>}
            <UiButton disabled={!samePriority(above)} onClick={() => move(runId, above.runId)}>上移</UiButton>
            <UiButton disabled={!samePriority(below)} onClick={() => move(runId, below.runId)}>下移</UiButton>
          </ButtonGroup>
        )}
      </article>
    );
  };

  return (
    <fieldset disabled={busy} aria-busy={busy} className="queue-board">
      {error && <p className="queue-error" role="alert">{error}</p>}
      {running && <RunControls key={running.runId} state={state} task={running}
        allowed={canDecide(running, viewerId, manager)} onAction={onAction}>
        <RunProgress task={running} state={state} />
      </RunControls>}
      {state && <CollaborationQueue state={state} viewerId={viewerId} manager={manager} submit={submit} />}
      {git && <GitActionList git={git} name={name} manager={manager} state={state} />}
      {!!pending.length && (
        <section aria-label="待处理">
          <h3>待处理 · {pending.length}</h3>
          <p>处理完所有待处理项后恢复普通队列。仍可发送新需求，默认加入等待队列。</p>
          {pending.map((item, i) => row(item, i, true))}
        </section>
      )}
      {!!waiting.length && (
        <section aria-label="等待执行">
          <h3>等待执行 · {waiting.length}</h3>
          {manager && <p>手动插队优先于管理员决策和自动返工。暂停时仅插队项可执行，不打断当前任务。相同优先级可拖动或上下移动。</p>}
          {waiting.map((item, i) => row(item, i, false))}
          {manager && (editor?.mode === "clear" ? <>
            <p>取消全部等待任务。正在执行的任务和待处理项保留。</p>
            <ButtonGroup>
              <UiButton onClick={() => setEditor(null)}>返回</UiButton>
              <UiButton variant="danger" onClick={() => submit({ action: "clear" })}>确认清空</UiButton>
            </ButtonGroup>
          </> : (
            <UiButton onClick={() => setEditor({ mode: "clear", value: "" })}>清空等待队列</UiButton>
          ))}
        </section>
      )}
    </fieldset>
  );
}
