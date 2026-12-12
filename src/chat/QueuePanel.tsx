import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Badge, ButtonGroup, FormField, Modal, UiButton } from "../components/ui";
import type { GroupState, Member, QueueAction, QueueItem } from "../types";
import { useGroupRules } from "../groups/groupRules";
import { displayReply, splitReply } from "./chatUi";
import { canDecide, moveWaiting } from "./queueAccess";
import { AppendedInstructions, RunControls, runPhase } from "./RunControls";
import "./queuePanel.css";

export type QueueCommand = Omit<QueueAction, "groupId"> | { action: "stop"; runId: string };

type Props = {
  state?: GroupState;
  queue: NonNullable<GroupState["queue"]>;
  members: Member[];
  manager: boolean;
  creator?: boolean;
  viewerId: string | null;
  onAction: (action: QueueCommand) => Promise<void>;
};

export function QueuePanel(props: Props) {
  const [open, setOpen] = useState(false);
  const { pending, waiting, running } = props.queue;
  const agent = props.members.find(member => member.id === running?.agentMemberId);
  return (
    <section className="queue-bar" aria-label="群任务队列">
      <div role="status">
        {running && <span>{agent?.displayName ?? "Agent"} · {runPhase(running, props.state)} · </span>}
        {pending.length > 0 && <><strong>队列已暂停</strong> · {pending.length} 项待处理 · </>}
        {pending.some(item => item.conflictKeywords?.length) && <strong>规则冲突 · </strong>}
        {waiting.length} 项等待执行
      </div>
      <UiButton onClick={() => setOpen(true)}>管理队列</UiButton>
      {!open && running?.warningId && (
        <RunControls key={running.runId} task={running} state={props.state} warningOnly
          allowed={canDecide(running, props.viewerId, props.manager)} onAction={props.onAction} />
      )}
      {open && createPortal(
        <Modal title="任务队列" onClose={() => setOpen(false)}>
          <QueueContents {...props} />
        </Modal>, document.body,
      )}
    </section>
  );
}

function QueueContents(props: Props) {
  // For unlinked platform admins the chat sender falls back to the owner.
  // Only the authenticated rules response can grant a one-time override.
  const checkOwner = props.manager && props.queue.pending.some(item => item.conflictKeywords?.length);
  const { rules, error, retry } = useGroupRules(checkOwner ? props.state?.group.id : undefined);
  return <>
    {error && <div role="alert">{error} <UiButton onClick={retry}>重新加载</UiButton></div>}
    <QueueBoard {...props} creator={rules?.canEdit} />
  </>;
}

type Editor = { mode: "append" | "agent" | "edit" | "terminate" | "clear"; runId?: string; value: string };

export function QueueBoard({ state, queue: { pending, waiting, running }, members, manager, creator, viewerId, onAction }: Props) {
  const [editor, setEditor] = useState<Editor | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const drag = useRef<string | null>(null);
  const name = (id: string) => members.find(m => m.id === id)?.displayName ?? "已移除成员";
  const agents = members.filter(member =>
    member.isActive && !member.systemLocked && (member.kind === "agent" || member.kind === "chatbot"),
  );

  const submit = async (input: Omit<QueueAction, "groupId">) => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await onAction(input);
      setEditor(null);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  };

  const move = (from: string, to: string) => {
    const order = moveWaiting(waiting, from, to);
    if (order) void submit({ action: "reorder", order });
  };

  const controls = (item: QueueItem, failed: boolean) => {
    if (!canDecide(item, viewerId, manager)) return null;
    const { runId } = item;
    const { prefix, body } = splitReply(item.instruction);
    const begin = (mode: Editor["mode"]) => setEditor({ mode, runId, value: mode === "edit" ? body : "" });
    if (item.conflictKeywords?.length) {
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
    const alternatives = agents.filter(agent => agent.id !== item.agentMemberId);
    if (editor?.runId !== runId) return (
      <ButtonGroup align="start">
        {failed ? <>
          {item.resumable ? (
            <UiButton variant="primary" onClick={() => submit({ action: "resume", runId })}>恢复执行</UiButton>
          ) : <>
            <UiButton variant="primary" onClick={() => submit({ action: "retry", runId })}>直接重试</UiButton>
            <UiButton onClick={() => begin("append")}>补充指令后重试</UiButton>
            <UiButton disabled={!alternatives.length} onClick={() => begin("agent")}>更换 Agent</UiButton>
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
        <UiButton variant="primary" disabled={!value.trim()} onClick={() => submit({
          runId, action: mode === "edit" ? "edit" : "retry",
          ...(mode === "agent" ? { agentMemberId: value } : { instruction: (mode === "edit" ? prefix : "") + value.trim() }),
        })}>{mode === "edit" ? "保存指令" : "确认重试"}</UiButton>
      </ButtonGroup>
    </>;
  };

  const row = (item: QueueItem, index: number, failed: boolean) => {
    const { runId, priority } = item;
    const sortable = !failed && manager && !busy;
    const above = waiting[index - 1];
    const below = waiting[index + 1];
    return (
      <article key={runId} className="queue-task"
        onDragOver={event => {
          if (sortable && drag.current && waiting.some(q => q.runId === drag.current && q.priority === priority)) {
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
          {priority && <Badge tone="accent">优先</Badge>}
          {sortable && waiting.length > 1 && (
            <span draggable className="queue-handle" onDragStart={event => {
              drag.current = runId;
              event.dataTransfer.effectAllowed = "move";
              event.dataTransfer.setData("text/plain", "任务排序");
            }} onDragEnd={() => { drag.current = null; }}>拖动排序</span>
          )}
        </div>
        <p>{displayReply(item.instruction, () => undefined)}</p>
        {!!item.conflictKeywords?.length && <>
          <p className="queue-error">命中冲突关键词 · {item.conflictKeywords.join("、")}</p>
          <p>修改后将按当前群规则重新判断。仅群创建者可放行本次任务。</p>
        </>}
        {!!item.error && !item.conflictKeywords?.length && <p className="queue-error">{item.error}</p>}
        {item.resumable && <p>任务已中断。恢复时会保留原记录，新建关联运行并带上原指令和已产生的输出。已写入的文件不会回滚。</p>}
        <AppendedInstructions entries={item.appended} />
        {controls(item, failed)}
        {manager && !failed && (
          <ButtonGroup align="start">
            <UiButton variant="primary" onClick={() => submit({ action: "jump", runId })}>插队</UiButton>
            <UiButton disabled={above?.priority !== priority} onClick={() => move(runId, above.runId)}>上移</UiButton>
            <UiButton disabled={below?.priority !== priority} onClick={() => move(runId, below.runId)}>下移</UiButton>
          </ButtonGroup>
        )}
      </article>
    );
  };

  return (
    <fieldset disabled={busy} aria-busy={busy} className="queue-board">
      {error && <p className="queue-error" role="alert">{error}</p>}
      {running && <RunControls key={running.runId} state={state} task={running}
        allowed={canDecide(running, viewerId, manager)} onAction={onAction} />}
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
          {manager && <p>插队可在暂停时优先执行，不打断当前任务。同优先级的任务可拖动或上下移动。</p>}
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
