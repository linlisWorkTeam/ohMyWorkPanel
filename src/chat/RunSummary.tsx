import { markdownExcerpt } from "./markdownLite";
import { finalText } from "./transcript";
import type { Message, TaskRun } from "../types";
import "./runSummary.css";

function sample(message: Message | undefined, limit = 150) {
  if (!message) return null;
  const plain = finalText(message.content).trim();
  if (!plain) return null;
  return markdownExcerpt(plain, limit);
}

function timestamp(at: number | null | undefined) {
  if (at == null) return "未上报";
  return new Date(at).toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

// Root requests only explain the goal of a delegated run. Do not present one
// as the worker's exact prompt, or a message creation time as the last heartbeat.
export function RunSummary({ run, messages, phase }: { run: TaskRun; messages: Message[]; phase?: string }) {
  const find = (id: string | null) => messages.find(m => m.id === id && m.groupId === run.groupId);
  const request = sample(find(run.rootMessageId));
  const output = sample(find(run.outputMessageId));
  return <div className="run-summary">
    <div><strong>原始需求</strong><p>{request || "当前记录未提供需求正文"}</p></div>
    {output && <div><strong>输出节选</strong><p>{output}</p></div>}
    <dl>
      <dt>运行编号</dt><dd><code>{run.id}</code></dd>
      <dt>执行阶段</dt><dd>{phase || "未上报"}</dd>
      <dt>阶段更新</dt><dd>{timestamp(run.phaseUpdatedAt)}</dd>
      <dt>开始时间</dt><dd>{timestamp(run.startedAt)}</dd>
      {run.completedAt != null && <><dt>结束时间</dt><dd>{timestamp(run.completedAt)}</dd></>}
      <dt>委派深度</dt><dd>{run.depth}</dd>
      {run.parentRunId && <><dt>父任务</dt><dd><code>{run.parentRunId}</code></dd></>}
    </dl>
  </div>;
}
