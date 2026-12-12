import { useId, useState, type ReactNode } from "react";
import { api } from "../api";
import { UiButton } from "../components/ui";
import type { RunDelivery, TaskRun } from "../types";
import "./runDelivery.css";

type Run = Pick<TaskRun, "id" | "groupId" | "status" | "startedAt">;

const terminal = {
  completed: "已完成", awaiting_review: "待审阅", changes_requested: "需修改",
  failed: "失败", cancelled: "已停止", interrupted: "已中断",
};

function list(items: string[]) {
  return items.length
    ? <ul>{items.map((item, index) => <li key={index}>{item}</li>)}</ul>
    : "未提供";
}

function diff(text: string | null) {
  return text ? <pre>{text}</pre> : "未提供";
}

export function DeliveryValues({ data: { elapsedMs, adapter, reported } }: { data: RunDelivery }) {
  const rows: [string, ReactNode, ReactNode][] = [
    ["文件", list(adapter.files), list(reported.files)],
    ["Diff", diff(adapter.diff), diff(reported.diff)],
    ["Token", adapter.tokens && adapter.tokens > 0 ? adapter.tokens : "未提供", "未提供"],
    ["测试", list(adapter.tests), list(reported.tests)],
    ["交付物", list(adapter.artifacts), list(reported.artifacts)],
  ];
  return (
    <table aria-label="交付明细">
      <thead><tr><th scope="col">交付项</th><th scope="col">适配器数据</th><th scope="col">Agent 自报</th></tr></thead>
      <tbody>
        {rows.map(([label, measured, declared]) => (
          <tr key={label}><th scope="row">{label}</th><td>{measured}</td><td>{declared}</td></tr>
        ))}
      </tbody>
      <tfoot>
        <tr><th scope="row">运行耗时</th><td colSpan={2}>{elapsedMs == null ? "未提供" : `${elapsedMs} 毫秒`}</td></tr>
      </tfoot>
    </table>
  );
}

type Result = "collapsed" | "loading" | "failed" | RunDelivery;

function DeliveryToggle({ runId, status }: { runId: string; status: string }) {
  const id = useId();
  const [result, setResult] = useState<Result>("collapsed");
  const expanded = result !== "collapsed";
  const load = async () => {
    setResult("loading");
    try {
      const value = await api.getRunDelivery(runId);
      setResult(value.runId === runId ? value : "failed");
    } catch {
      setResult("failed");
    }
  };

  return (
    <div className="run-delivery">
      <UiButton type="button" size="sm" aria-expanded={expanded} aria-controls={expanded ? id : undefined}
        disabled={result === "loading"} onClick={() => expanded ? setResult("collapsed") : load()}>
        {expanded ? "收起交付结果" : "交付结果"}
      </UiButton>
      {expanded && (
        <section id={id} aria-label="交付结果" aria-busy={result === "loading"}>
          <strong>运行状态 · {status}</strong>
          {result === "loading" ? <span role="status">正在加载交付结果…</span> :
            result === "failed" ? <div role="alert">
              无法加载交付结果。 <UiButton type="button" size="sm" onClick={load}>重新加载</UiButton>
            </div> : <DeliveryValues data={result} />}
        </section>
      )}
    </div>
  );
}

export function RunDeliveryButton({ run }: { run: Run }) {
  if (run.status === "running" || run.status === "queued") return null;
  if (["failed", "cancelled", "interrupted"].includes(run.status) && run.startedAt == null) return null;
  // Keep responses and expansion state scoped to the selected group and run.
  return <DeliveryToggle key={JSON.stringify([run.groupId, run.id])} runId={run.id} status={terminal[run.status]} />;
}
