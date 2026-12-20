import { useEffect, useState } from "react";
import { api } from "../api";
import { ButtonGroup, FormField, UiButton } from "../components/ui";
import { dateText, pollMonitor, type HostMetrics, outcomeRate, reportDates, type Counts, type Dimension, type Period, type Report } from "./report";
import type { AlertReport } from "./alerts";
import { HostResources } from "./HostResources";
import { RuntimeHealth } from "./RuntimeHealth";
import { MonitorAlerts } from "./MonitorAlerts";
import { RunTrace } from "./RunTrace";
import "./report.css";

const dimensions: Record<Dimension, string> = { global: "全局", group: "群", agent: "Agent", task: "任务运行",
  user: "发起用户", model: "请求模型", version: "项目版本", goal: "Goal" };

function mean(value: number | null) {
  if (value === null) return "未提供";
  return value >= 1000 ? (value / 1000).toFixed(2) + " 秒" : Math.round(value) + " ms";
}

export function Overview({ counts }: { counts: Counts }) {
  return <dl className="report-summary">
    <div><dt>任务运行</dt><dd>{counts.runs}</dd><small>{counts.agents} 名执行成员</small></div>
    <div><dt>成功率</dt><dd>{outcomeRate(counts, "completed")}</dd><small>已完成 {counts.completed}</small></div>
    <div><dt>失败率</dt><dd>{outcomeRate(counts, "failed")}</dd><small>失败 {counts.failed}</small></div>
    <div><dt>平均耗时</dt><dd>{mean(counts.meanMs)}</dd><small>有效计时 {counts.timed} 次</small></div>
    <div><dt>已上报 Token</dt><dd>{counts.knownTokens ?? "未提供"}</dd><small>{counts.unknownRuns} 次用量未知</small></div>
    <div><dt>上报估算费用 · USD</dt>
      <dd>{counts.knownUsdMicros == null ? "未提供" : (counts.knownUsdMicros / 1_000_000).toFixed(6)}</dd>
      <small>{counts.incompleteCosts} 次费用不完整</small>
    </div>
  </dl>;
}

type Selection = { period: Period; start: string; end: string; by: Dimension };
function initial(): Selection {
  const today = dateText(new Date());
  return { period: "today", start: today, end: today, by: "global" };
}

function Results({ selection }: { selection: Selection }) {
  const [data, setData] = useState<Report>();
  const [offset, setOffset] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(false);
  const [asOf, setAsOf] = useState<Date>();
  const { period, start, end, by } = selection;
  const valid = reportDates(period, start, end, new Date());
  // Changing filters remounts Results. Never display a late response under new labels.
  async function load(index: number) {
    const now = index && asOf ? asOf : new Date();
    const range = reportDates(period, start, end, now);
    if (!range || busy) return;
    setBusy(true);
    setError(false);
    try {
      const next = await api.platformReport({ ...range, by, offset: index });
      setOffset(index);
      setAsOf(now);
      setData(next);
    } catch {
      setError(true);
      setData(undefined);
    } finally {
      setBusy(false);
    }
  }
  const counts = data?.totals;
  return <>
    <ButtonGroup align="start">
      <UiButton variant="primary" disabled={!valid || busy} onClick={() => void load(0)}>
        {busy ? "统计中…" : data ? "刷新统计" : "查询统计"}
      </UiButton>
      {data && asOf && <small>查询于 {asOf.toLocaleString()}</small>}
    </ButtonGroup>
    {!valid && <p role="alert">请选择有效日期，结束日不能早于开始日。</p>}
    {error && <p role="alert">无法读取全局统计，请检查管理员权限或重新查询。</p>}
    {counts && data && <>
      <Overview counts={counts} />
      <p>执行中 {counts.running} · 排队 {counts.queued} · 其他 {counts.other}。比率仅统计完成和失败的运行，平均耗时只计其中有完整计时的记录。金额仅汇总已上报的美元估算值，结算以账单为准。</p>
      {by !== "global" && <>
        <h4>按{dimensions[by]}统计 · {data.totalRows} 项</h4>
        {data.rows.map(row => <details key={row.id}>
          <summary>
            <span>{row.name}<small>{row.id && row.id !== row.name && row.id + " · "}最近 {new Date(row.lastAt).toLocaleString()}</small></span>
            <span>{row.counts.runs} 次 · 成功率 {outcomeRate(row.counts, "completed")}</span>
          </summary>
          <Overview counts={row.counts} />
          {by === "task" && <RunTrace runId={row.id} />}
          <p>执行中 {row.counts.running} · 排队 {row.counts.queued} · 其他 {row.counts.other}</p>
        </details>)}
        <ButtonGroup>
          {offset > 0 && <UiButton disabled={busy} onClick={() => void load(Math.max(0, offset - 20))}>上一页</UiButton>}
          {offset + data.rows.length < data.totalRows && <UiButton disabled={busy} onClick={() => void load(offset + 20)}>下一页</UiButton>}
        </ButtonGroup>
      </>}
    </>}
  </>;
}

export function PlatformReport() {
  const [sample, setSample] = useState<HostMetrics | null>();
  useEffect(() => pollMonitor(api.getHostMetrics, setSample), []);
  const [alerts, setAlerts] = useState<AlertReport | null>();
  const [selection, select] = useState(initial);
  function patch(change: Partial<Selection>) {
    select(previous => ({ ...previous, ...change }));
  }
  return <section className="platform-report" aria-label="全局任务监控">
    <MonitorAlerts sample={sample} data={alerts} setData={setAlerts} />
    <HostResources sample={sample} limits={alerts?.limits} />
    <RuntimeHealth />
    <div className="host-resources task-report">
    <h3>全局任务监控</h3>
    <p>按运行创建时间统计全部群，使用本地日期。重试产生的新运行独立计数。</p>
    <div className="report-query">
      <FormField label="统计维度">
        <select value={selection.by} onChange={e => patch({ by: e.target.value as Dimension })}>
          {Object.entries(dimensions).map(([key, name]) => <option key={key} value={key}>{name}</option>)}
        </select>
      </FormField>
      <FormField label="统计时段">
        <select value={selection.period} onChange={e => patch({ period: e.target.value as Period })}>
          <option value="today">今天</option><option value="week">本周</option><option value="month">本月</option>
          <option value="custom">自定义日期</option>
        </select>
      </FormField>
      {selection.period === "custom" && <>
        <FormField label="开始日期">
          <input type="date" value={selection.start} onChange={e => patch({ start: e.target.value })} />
        </FormField>
        <FormField label="结束日期">
          <input type="date" value={selection.end} onChange={e => patch({ end: e.target.value })} />
        </FormField>
      </>}
    </div>
    <Results key={JSON.stringify(selection)} selection={selection} />
    </div>
  </section>;
}
