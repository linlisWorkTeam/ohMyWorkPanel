import { useEffect, useState } from "react";
import { api } from "../api";
import { ButtonGroup, FormField, PageShell, UiButton } from "../components/ui";
import type { LogEntry, LogLevel } from "../types";
import { watchLogs, type LogPage, type LogSearch } from "./logSearch";
import "./logSearch.css";

const PAGE = 50;
const levels: Record<LogLevel, string> = { debug: "调试", info: "信息", warn: "警告", error: "错误" };

export function LogsPanel({ isAdmin, onError }: { isAdmin: boolean; onError?: (message: string) => void }) {
  return isAdmin ? <PlatformLogs onError={onError} /> : null;
}

function Entry({ entry }: { entry: LogEntry }) {
  return <li>
    <header>
      <strong data-level={entry.level}>{levels[entry.level as LogLevel] ?? entry.level}</strong>
      <span>{entry.source}</span>
      <time>{new Date(entry.createdAt).toLocaleString()}</time>
    </header>
    <p>{entry.message}</p>
    <details>
      <summary>日志详情</summary>
      <small>日志 ID · {entry.id}</small>
      {entry.details && <pre>{entry.details}</pre>}
    </details>
  </li>;
}

function PlatformLogs({ onError }: { onError?: (message: string) => void }) {
  const [draft, update] = useState<LogSearch>({});
  const [query, search] = useState<LogSearch>({});
  const [page, setPage] = useState<LogPage | null>();
  const [clearing, setClearing] = useState(false);
  const [failed, setFailed] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [receipt, setReceipt] = useState("");
  const offset = query.offset ?? 0;
  const history = !!query.snapshot;
  useEffect(() => {
    if (!clearing) return watchLogs(query, api.searchLogs, setPage);
  }, [query, clearing]);

  function apply(next: LogSearch) {
    setReceipt("");
    setPage(undefined);
    search(next);
  }
  function latest() {
    apply({ ...query, offset: 0, snapshot: undefined });
  }
  async function save() {
    if (clearing || exporting || !page || page.expired) return;
    setExporting(true);
    setReceipt("");
    try {
      const total = await api.exportLogs({ ...query, snapshot: page.snapshot });
      setReceipt(total === null ? "已取消导出。" : "已生成 " + total + " 条脱敏日志的 JSON 文件。");
    } catch {
      setReceipt("未能导出。请重新查询并选择新的 JSON 文件。");
    } finally {
      setExporting(false);
    }
  }
  async function clear() {
    if (clearing || !confirm("将清空所有群的平台日志，包含筛选之外的记录。操作不可恢复，确认清空？")) return;
    setClearing(true);
    setFailed(false);
    try {
      await api.clearLogs();
      latest();
    } catch {
      setFailed(true);
      onError?.("日志清理失败，请检查权限后重试。");
    } finally {
      setClearing(false);
    }
  }
  return <PageShell className="platform-logs" density="compact">
    <section aria-label="平台日志">
      <h3>平台日志</h3>
      <form onSubmit={event => { event.preventDefault(); apply({ ...draft }); }}>
        <div className="log-filters">
          <FormField label="级别">
            <select value={draft.level ?? ""} onChange={e => update({ ...draft, level: (e.target.value || undefined) as LogLevel | undefined })}>
              <option value="">全部级别</option>
              {Object.entries(levels).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
            </select>
          </FormField>
          <FormField label="日志来源">
            <input maxLength={128} value={draft.source ?? ""} placeholder="例如 run_phase"
              onChange={e => update({ ...draft, source: e.target.value })} />
          </FormField>
          <FormField label="搜索日志">
            <input type="search" maxLength={128} value={draft.text ?? ""} placeholder="关键词或运行 ID"
              onChange={e => update({ ...draft, text: e.target.value })} />
          </FormField>
        </div>
        <ButtonGroup align="start">
          <UiButton type="submit" variant="primary" disabled={clearing}>查询日志</UiButton>
          <UiButton type="button" disabled={clearing} onClick={() => { update({}); apply({}); }}>重置筛选</UiButton>
          <UiButton type="button" disabled={clearing} onClick={latest}>{history ? "返回最新日志" : "刷新日志"}</UiButton>
        </ButtonGroup>
      </form>
      <small>{history ? "正在查看历史，已暂停刷新" : "每 3 秒刷新"} · 仅搜索脱敏后的内容</small>
      {receipt && <p role="status">{receipt}</p>}
      {failed && <p role="alert">日志清理失败，请检查权限后重试。</p>}
      {page === null ? <p role="alert">无法读取平台日志，请检查管理员权限或重试。</p>
        : page === undefined ? <p>正在读取日志…</p>
        : page.expired ? <p role="alert">这批日志已清空，请返回最新日志。</p>
        : <>
          <p>共 {page.total} 条{page.entries.length > 0 && ` · 第 ${offset + 1} 至 ${offset + page.entries.length} 条`}
            {query.level && " · " + levels[query.level]}{query.source && " · 来源 " + query.source}
            {query.text && " · 关键词 " + query.text}</p>
          <ButtonGroup align="start">
            {offset > 0 && <UiButton onClick={() => apply({ ...query, offset: offset - PAGE })}>上一页日志</UiButton>}
            {offset + PAGE < page.total && <UiButton onClick={() => apply({ ...query, snapshot: page.snapshot, offset: offset + PAGE })}>下一页日志</UiButton>}
            <UiButton disabled={exporting || clearing || !page.total} onClick={() => void save()}>
              {exporting ? "正在导出…" : "导出筛选结果"}
            </UiButton>
            <UiButton variant="danger" disabled={clearing || exporting} onClick={() => void clear()}>清空所有日志</UiButton>
          </ButtonGroup>
          {page.total === 0 && <p>没有匹配的日志。</p>}
          <ol>{page.entries.map(entry => <Entry entry={entry} key={entry.id} />)}</ol>
        </>}
    </section>
  </PageShell>;
}
