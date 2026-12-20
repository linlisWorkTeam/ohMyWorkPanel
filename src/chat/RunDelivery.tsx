import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { api } from "../api";
import { Icon, UiButton } from "../components/ui";
import type { RunDelivery, TaskRun } from "../types";
import "./runDelivery.css";

type Run = Pick<TaskRun, "id" | "groupId" | "status" | "startedAt">;

const terminal = {
  completed: "已完成", awaiting_review: "待审阅", changes_requested: "需修改",
  failed: "失败", cancelled: "已停止", interrupted: "已中断",
};

function CopyReference({ value }: { value: string }) {
  const [feedback, setFeedback] = useState("");
  async function copy() {
    try {
      await navigator.clipboard.writeText(value);
      setFeedback("已复制");
    } catch {
      setFeedback("请手动选择原文");
    }
  }
  return <>
    <code>{value}</code>
    <button className="copy-reference" type="button" title="复制完整值" onClick={() => void copy()} aria-label={"复制完整值 " + value}>
      <Icon name={feedback === "已复制" ? "check" : "copy"} size={16} />
    </button>
    {feedback && <span role="status">{feedback}</span>}
  </>;
}

function list(items: string[], copyable = false) {
  return items.length ? <ul>{items.map((item, index) => (
    <li key={index}>{copyable ? <CopyReference value={item} /> : item}</li>
  ))}</ul> : "未提供";
}

function diff(text: string | null) {
  return text ? <pre>{text}</pre> : "未提供";
}

function elapsedTime(ms: number | null) {
  if (ms == null || !Number.isFinite(ms) || ms < 0) return "未提供";
  if (ms < 60000) return `${ms} 毫秒`;
  const hours = Math.floor(ms / 3600000);
  const minutes = Math.floor(ms / 60000) % 60;
  const seconds = (ms % 60000) / 1000;
  return [hours && `${hours} 小时`, minutes && `${minutes} 分钟`, seconds && `${seconds} 秒`]
    .filter(Boolean).join(" ");
}

export function DeliveryValues({ data: { elapsedMs, adapter, reported } }: { data: RunDelivery }) {
  const rows: [string, ReactNode, ReactNode][] = [
    ["文件", list(adapter.files, true), list(reported.files, true)],
    ["Diff", diff(adapter.diff), diff(reported.diff)],
    ["Token", adapter.tokens && adapter.tokens > 0 ? adapter.tokens : "未提供", "未提供"],
    ["测试", list(adapter.tests), list(reported.tests)],
    ["交付物", list(adapter.artifacts, true), list(reported.artifacts, true)],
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
        <tr><th scope="row">运行耗时</th><td colSpan={2}>{elapsedTime(elapsedMs)}</td></tr>
      </tfoot>
    </table>
  );
}

type Result = "collapsed" | "loading" | "failed" | RunDelivery;

function DeliveryToggle({ runId, status, empty }: { runId: string; status: keyof typeof terminal; empty?: boolean }) {
  const id = useId();
  const [result, setResult] = useState<Result>("collapsed");
  const expanded = result !== "collapsed";
  const section = useRef<HTMLElement>(null);
  useEffect(() => {
    // A result opened just above the composer can otherwise appear below the fold.
    if (result === "collapsed" || result === "loading" || !section.current) return;
    const trigger = section.current.previousElementSibling;
    const position = trigger?.getBoundingClientRect();
    if (trigger && position && trigger.contains(document.elementFromPoint(
      position.x + position.width / 2, position.y + position.height / 2,
    ))) section.current.scrollIntoView({ block: "nearest" });
  }, [result]);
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
        <section ref={section} id={id} aria-label="交付结果" aria-busy={result === "loading"}>
          <strong>运行状态 · {empty ? "运行结束，待核对" : terminal[status]}</strong>
          {empty && <p role="note">未提供正文。请核对文件、交付物和测试记录，确认是否满足本次需求。</p>}
          {status === "failed" && <div role="note" className="delivery-failed">
            运行 <code>{runId}</code> 已失败。下方仅保留原始记录，即使部分测试通过，也不能据此判定交付通过验收。
          </div>}
          {result === "loading" ? <span role="status">正在加载交付结果…</span> :
            result === "failed" ? <div role="alert">
              无法加载交付结果。 <UiButton type="button" size="sm" onClick={load}>重新加载</UiButton>
            </div> : <DeliveryValues data={result} />}
        </section>
      )}
    </div>
  );
}

export function RunDeliveryButton({ run, empty }: { run: Run; empty?: boolean }) {
  if (run.status === "running" || run.status === "queued") return null;
  if (["failed", "cancelled", "interrupted"].includes(run.status) && run.startedAt == null) return null;
  // Keep responses and expansion state scoped to the selected group and run.
  return <DeliveryToggle key={JSON.stringify([run.groupId, run.id])} runId={run.id} status={run.status} empty={empty && run.status === "completed"} />;
}
