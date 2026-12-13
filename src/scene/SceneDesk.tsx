import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ButtonGroup, FormField, Modal, UiButton } from "../components/ui";
import { ActorHistory } from "./ActorHistory";
import { RunControls } from "../chat/RunControls";
import { RunProgress } from "../chat/RunProgress";
import { canDecide } from "../chat/queueAccess";
import { displayedModel } from "../members/modelChoice";
import type { GroupState, Member } from "../types";
import { actorsIn, canSendTo, resumableTasks, sceneRequest, type SceneActions } from "./desk";
import "./desk.css";

type Props = {
  state: GroupState;
  actions?: SceneActions;
  selected: string | null;
  select: (id: string | null) => void;
  onProfile: (member: Member) => void;
};

export function SceneDesk({ state, actions, selected, select, onProfile }: Props) {
  const actors = actorsIn(state);
  const member = actors.find(a => a.id === selected);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const dragging = useRef(false);
  if (!actions) return null;
  const { group } = state;
  const { manager, sender, act } = actions;
  const rooms = actions.groups.filter(g => !g.archived || g.id === group.id);
  const running = state.queue?.running;
  const task = running && member?.id === running.agentMemberId ? running : null;
  const paused = member ? resumableTasks(state, member, sender, manager) : [];
  const canSend = !!member && canSendTo(state, member.id, sender);
  const writable = !!sender && !group.archived;
  const pick = (id: string | null) => {
    if (busy) return;
    dragging.current = false;
    setError("");
    select(id);
  };
  const submit = async (operation: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await operation();
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  };
  const send = () => submit(async () => {
    if (!member || !canSend) return;
    const { request, recipient } = sceneRequest(state, member, draft, sender);
    await actions.send(request, recipient);
    setDraft("");
    select(null);
  });
  return <>
    <div className="scene-tools">
      {rooms.length > 1 && <FormField label="切换场景">
        <select value={group.id} onChange={e => {
          const destination = rooms.find(g => g.id === e.target.value);
          if (destination && destination.id !== group.id) actions.switchGroup(destination);
        }}>
          {rooms.map(g => <option key={g.id} value={g.id}>{g.name}</option>)}
        </select>
      </FormField>}
      {writable && actors.length > 0 &&
        <UiButton onClick={() => pick(actors.find(a => canSendTo(state, a.id, sender))?.id ?? actors[0].id)}>
          {draft ? "继续编辑任务" : "新建场景任务"}
        </UiButton>}
    </div>
    {member && createPortal(<Modal title="场景任务" onClose={() => pick(null)}>
      <div className="scene-desk">
        <header>
          <div><strong>{member.displayName}</strong><p>{member.roleDescription || "暂无职责说明"}</p>
            <small>{member.adapter} · {displayedModel(member.model) || "默认模型"}</small>
          </div>
          {!group.isSystem && !group.archived && <UiButton disabled={busy} onClick={() => {
            pick(null);
            onProfile(member);
          }}>查看成员资料</UiButton>}
        </header>
        {task && <RunControls key={task.runId} task={task} state={state}
          allowed={writable && canDecide(task, sender, manager)} onAction={act}>
          <RunProgress task={task} state={state} />
        </RunControls>}
        {paused.map(item => <section key={item.runId}>
          <p>已中断 · {item.instruction}。恢复会带上原指令和已有输出，新建关联运行。</p>
          <UiButton disabled={busy} onClick={() => void submit(() => act({ action: "resume", runId: item.runId }))}>
            恢复执行
          </UiButton>
        </section>)}
        <ActorHistory key={JSON.stringify([group.id, member.id, sender])} groupId={group.id} memberId={member.id} />
        {writable && <>
          <FormField label="任务内容" hint="在本群公开发送。可以直接选择成员，或把草稿拖到成员上，再确认发送。">
            <textarea value={draft} rows={3} disabled={busy} onChange={e => setDraft(e.target.value)} />
          </FormField>
          <section className="scene-targets" aria-label="选择接收成员">
            <span draggable={!!draft.trim() && !busy} onDragStart={event => {
              if (!draft.trim() || busy) return event.preventDefault();
              event.dataTransfer.effectAllowed = "move";
              event.dataTransfer.setData("application/x-workpanel-draft", "scene");
              dragging.current = true;
            }} onDragEnd={() => { dragging.current = false; }}>⠿ 拖动草稿</span>
            {actors.map(actor => {
              const enabled = !busy && canSendTo(state, actor.id, sender);
              return <UiButton key={actor.id} disabled={!enabled} aria-pressed={member.id === actor.id}
                onClick={() => pick(actor.id)}
                onDragOver={event => { if (enabled && dragging.current) event.preventDefault(); }}
                onDrop={event => {
                  event.preventDefault();
                  if (enabled && dragging.current && event.dataTransfer.getData("application/x-workpanel-draft") === "scene") {
                    pick(actor.id);
                  }
                }}>{actor.displayName}</UiButton>;
            })}
          </section>
          {!canSend && <p>该成员当前不能接收新任务。</p>}
        </>}
        {error && <p role="alert">{error}</p>}
        <ButtonGroup>
          <UiButton disabled={busy} onClick={() => pick(null)}>返回场景</UiButton>
          {writable && <UiButton variant="primary" disabled={busy || !canSend || !draft.trim()}
            onClick={() => void send()}>发送给 {member.displayName}</UiButton>}
        </ButtonGroup>
      </div>
    </Modal>, document.body)}
  </>;
}
