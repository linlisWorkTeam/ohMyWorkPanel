import { PHASE_LABEL } from "../components/uiShared";
import { findRequest, RequestCard } from "../chat/Collaboration";
import { MessageHandoffs } from "../chat/MessageHandoffs";
import { messagesForDisplay } from "../chat/chatUi";
import type { GroupState, TaskRun } from "../types";
import { sceneLabels, sceneStateForRun } from "./sceneModel";
import "../chat/collaboration.css";
import "./flow.css";

function progress(run: TaskRun) {
  return run.status === "running" && run.phase && Object.hasOwn(PHASE_LABEL, run.phase)
    ? PHASE_LABEL[run.phase] : sceneLabels[sceneStateForRun(run.status, run.phase)];
}

function taskTitle(state: GroupState, run: TaskRun) {
  if (state.queue?.goalRunIds?.includes(run.id)) return "目标任务";
  if (state.isolatedCollaborationRunIds?.includes(run.id)) return "跨群协作";
  if (state.reworks?.[run.id]?.decision) return "管理员决策";
  if (state.delegations?.some(item => item.runId === run.id)) return "受托任务";
  if (run.parentRunId) return "关联任务";
  const root = state.messages.find(m => m.id === run.rootMessageId && m.groupId === run.groupId);
  if (root?.status !== "completed" || root.parentRunId ||
      !state.members.some(m => m.groupId === run.groupId && m.id === root.senderMemberId && m.kind === "user")) {
    return "当前任务";
  }
  const text = messagesForDisplay([root], state.members, state.reworks, [run])[0].content.trim();
  if (!text || /^\s*!/mu.test(text)) return "当前任务";
  const chars = Array.from(text);
  return chars.slice(0, 120).join("") + (chars.length > 120 ? "…" : "");
}

export function SceneFlow({ state }: { state: GroupState }) {
  const groupId = state.group.id;
  const members = state.members.filter(m => m.groupId === groupId);
  const actors = new Map(members.filter(m => m.kind !== "user").map(m => [m.id, m.displayName]));
  const runs = new Map(state.runs.filter(r => r.groupId === groupId).map(r => [r.id, r]));
  const current = [...runs.values()].filter(r => r.status === "running" && actors.has(r.agentMemberId));
  const waiting = state.queue?.waiting.length ?? [...runs.values()].filter(r => r.status === "queued").length;
  const edges = (state.delegations ?? []).flatMap(edge => {
    const child = runs.get(edge.runId);
    if (!child || !actors.has(edge.fromMemberId) || !actors.has(child.agentMemberId)
        || edge.fromMemberId === child.agentMemberId) return [];
    if (edge.kind === "task") {
      const parent = child.parentRunId && runs.get(child.parentRunId);
      if (!parent || parent.agentMemberId !== edge.fromMemberId || child.depth !== parent.depth + 1 ||
          parent.outputMessageId !== child.rootMessageId) return [];
    } else if (edge.kind !== "goal" || child.parentRunId || child.depth !== 0) return [];
    return [{ ...edge, child }];
  });
  const messages = new Map(state.messages.filter(m => m.groupId === groupId && m.status === "completed")
    .map(m => [m.id, m]));
  const handoffs = (state.handoffs ?? []).flatMap(card => {
    const message = messages.get(card.sourceMessageId);
    return message && message.senderMemberId === card.sourceMemberId
      && !members.some(m => m.id === message.senderMemberId && m.kind === "user") ? [{ card, message }] : [];
  });
  const requests = (state.collaborations ?? []).filter(card => {
    const message = messages.get(card.messageId);
    return message && findRequest(state.collaborations, groupId, message.id, !actors.has(message.senderMemberId)) === card;
  });
  const count = edges.length + requests.length + handoffs.length;

  return (
    <section className="scene-flow" aria-label="任务与协作">
      <div className="scene-running">
        {current.length === 0 && <span>暂无执行中的任务</span>}
        {current.map(run => (
          <div key={run.id}>
            <strong>{actors.get(run.agentMemberId)} · {progress(run)}</strong>
            <span>{taskTitle(state, run)}</span>
          </div>
        ))}
        <span>排队 {waiting} 项</span>
      </div>
      {count > 0 && (
        <details className="scene-relations">
          <summary>协作关系 · 委派 {edges.length} · A2A 交接 {handoffs.length} · 跨群 {requests.length}</summary>
          {edges.length > 0 && <ol aria-label="任务委派关系">
            {edges.map(({ child, kind, fromMemberId }) => (
              <li key={child.id}>
                <small>{kind === "goal" ? "目标委派" : "任务委派"}</small>
                <strong>{actors.get(fromMemberId)}</strong>
                <span aria-label="委派给">→</span>
                <strong>{actors.get(child.agentMemberId)}</strong>
                <span>{progress(child)}</span>
              </li>
            ))}
          </ol>}
          {handoffs.map(({ message, card }) => (
            <MessageHandoffs key={JSON.stringify([message.id, card.targetMemberId])}
              message={message} members={members} handoffs={[card]} />
          ))}
          {requests.map(card => <RequestCard key={card.id} card={card} />)}
        </details>
      )}
    </section>
  );
}
