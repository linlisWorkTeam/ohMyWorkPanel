import { useEffect, useState } from "react";
import { api } from "../api";
import { ButtonGroup, UiButton } from "../components/ui";
import { traceLabels, type Trace } from "./trace";

const time = (value: number) => new Date(value).toLocaleString();

function Timeline({ runId }: { runId: string }) {
  const [trace, setTrace] = useState<Trace | null>();
  useEffect(() => {
    let active = true;
    api.monitorTrace(runId).then(data => { if (active) setTrace(data); }, () => { if (active) setTrace(null); });
    return () => { active = false; };
  }, [runId]);
  if (trace === undefined) return <p>正在读取执行链…</p>;
  if (trace === null) return <p role="alert">无法读取执行链，请重新查询。</p>;
  const { roles, states, steps } = traceLabels;
  return <section className="run-trace" aria-label="任务执行链">
    <p>{trace.linked ? "同一需求的全部已确认运行，包含所选日期之外的记录。" : "未确认需求关联，仅展示当前运行。"}</p>
    <ol>
      {trace.nodes.map(node => <li key={node.id} aria-current={runId === node.id ? "step" : undefined}>
        <strong>{runId === node.id && "当前运行 · "}{roles[node.role]} · {node.member} · {states[node.status]}</strong>
        <p>运行 ID · {node.id}</p>
        {node.parent && <p>父运行 · {node.parent}</p>}
        {node.retryOf && <p>重试来源 · {node.retryOf}</p>}
        <p>创建于 {time(node.createdAt)}
          {node.startedAt != null && " · 开始于 " + time(node.startedAt)}
          {node.completedAt != null && " · 结束于 " + time(node.completedAt)}</p>
        {node.phases.length > 0 ? <ul>
          {node.phases.map((step, i) => <li key={i}>{steps[step.name]} · {time(step.at)}</li>)}
        </ul> : <small>没有阶段记录</small>}
      </li>)}
    </ol>
  </section>;
}

export function RunTrace({ runId }: { runId: string }) {
  const [open, toggle] = useState(false);
  return <>
    <ButtonGroup align="start">
      <UiButton aria-expanded={open} onClick={() => toggle(!open)}>{open ? "收起执行链" : "查看执行链"}</UiButton>
    </ButtonGroup>
    {open && <Timeline key={runId} runId={runId} />}
  </>;
}
