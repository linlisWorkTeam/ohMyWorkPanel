import { useState } from "react";
import { api } from "../api";
import { ButtonGroup, UiButton } from "../components/ui";
import { runStatusLabel } from "../members/RunDetails";
import type { SceneHistory } from "./history";

export function HistoryPage({ history }: { history: SceneHistory }) {
  const { totalRuns, completed, running, queued, knownTokens, unknownRuns } = history;
  return <>
    <p>共 {totalRuns} 次 · 已完成 {completed} · 执行中 {running} · 排队 {queued} · 其他 {totalRuns - completed - running - queued}</p>
    <p>已上报 Token {knownTokens ?? "未提供"} · {unknownRuns} 次用量未知</p>
    <ol>
      {history.runs.map(row => (
        <li key={row.runId}>
          <strong>{runStatusLabel(row.status)}</strong> · {new Date(row.createdAt).toLocaleString()}
          <p>耗时 {row.elapsedMs === null ? "未提供" : row.elapsedMs + " ms"} · Token {row.tokens ?? "未提供"}</p>
          <small>运行编号 {row.runId}</small>
        </li>
      ))}
    </ol>
  </>;
}

/** The parent keys this component by group, actor and viewer. A late page
 * stays in the old component, even if a different actor opens immediately. */
export function ActorHistory({ groupId, memberId }: { groupId: string; memberId: string }) {
  const [page, setPage] = useState<SceneHistory>();
  const [error, setError] = useState(false);
  const [busy, setBusy] = useState(false);
  const [cursors, setCursors] = useState<string[]>([]);
  const load = async (next: string[]) => {
    if (busy) return;
    setBusy(true);
    setError(false);
    try {
      const history = await api.sceneHistory(groupId, memberId, next.at(-1));
      setCursors(next);
      setPage(history);
    } catch {
      setPage(undefined);
      setError(true);
    } finally {
      setBusy(false);
    }
  };
  const last = page?.runs.at(-1)?.runId;
  return <section className="actor-history" aria-label="历史任务与用量" aria-busy={busy}>
    <ButtonGroup align="start">
      <UiButton disabled={busy} onClick={() => void load([])}>
        {page ? "刷新历史" : "查看历史与用量"}
      </UiButton>
      {page && <UiButton disabled={busy} onClick={() => setPage(undefined)}>收起历史</UiButton>}
    </ButtonGroup>
    {error && <p role="alert">暂时无法查看任务历史，请检查群访问权限或重新读取。</p>}
    {page && <>
      <HistoryPage history={page} />
      <ButtonGroup>
        {cursors.length > 0 && <UiButton disabled={busy} onClick={() => void load(cursors.slice(0, -1))}>较新记录</UiButton>}
        {page.hasMore && last && <UiButton disabled={busy} onClick={() => void load([...cursors, last])}>更早记录</UiButton>}
      </ButtonGroup>
    </>}
  </section>;
}
