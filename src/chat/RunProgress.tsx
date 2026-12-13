import { LazyChannelPart, PhaseTrail } from "../components/furniture";
import { partsToPlainText, projectContentForList } from "./messageContent";
import type { GroupState, RunningTask } from "../types";

export function RunProgress({ task, state }: { task: RunningTask; state?: GroupState }) {
  const run = state?.runs.find(row => row.id === task.runId && row.agentMemberId === task.agentMemberId);
  const output = run?.outputMessageId ? state?.messages.find(message =>
    message.id === run.outputMessageId && message.senderMemberId === task.agentMemberId,
  ) : undefined;
  const text = output && partsToPlainText(projectContentForList(output.content).content).trim();
  return (
    <div className="run-progress">
      <p>{text ? (text.length > 240 ? "…" + text.slice(-240) : text) : "等待首段可见输出"}</p>
      {run && <PhaseTrail runId={task.runId} />}
      {output?.hasArtifact && state ? (
        <LazyChannelPart key={output.id} groupId={state.group.id} messageId={output.id}
          channel="artifact" label="工具日志" streaming />
      ) : <small>适配器尚未提供工具日志</small>}
    </div>
  );
}
