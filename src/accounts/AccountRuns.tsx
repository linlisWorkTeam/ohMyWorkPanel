import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { Status } from "../components/furniture";
import { ButtonGroup, Modal, UiButton } from "../components/ui";
import { shouldResyncAfterWsEvent } from "../observability/realtimeWs";
import type { ChatEvent } from "../types";
import { RUN_PAGE_SIZE, watchHistory, type HistoryReader, type HistoryState, type RunHistory } from "./runHistory";
import "./accountRuns.css";

export function AccountRuns({ client, close }: { client: HistoryReader; close: () => void }) {
  const [query, setQuery] = useState(() => ({ offset: 0, hidden: document.hidden }));
  const [snapshot, setSnapshot] = useState<{ query: typeof query; state: HistoryState }>();
  const state = snapshot?.query === query ? snapshot.state : "loading";

  useEffect(() => {
    if (query.hidden) {
      setSnapshot(undefined);
      return;
    }
    return watchHistory(client, query.offset, value => setSnapshot({ query, state: value }));
  }, [client, query]);

  useEffect(() => {
    const recheck = () => setQuery({ offset: 0, hidden: document.hidden });
    const unlisten = listen<ChatEvent>("chat-event", ({ payload }) => {
      if (payload.kind?.startsWith("member_") || shouldResyncAfterWsEvent(payload.kind)) recheck();
    });
    document.addEventListener("visibilitychange", recheck);
    return () => {
      document.removeEventListener("visibilitychange", recheck);
      void unlisten.then(stop => stop());
    };
  }, []);

  const onPage = (offset: number) => setQuery({ offset, hidden: document.hidden });
  return (
    <Modal title="任务历史" onClose={close}>
      <div className="account-runs">
        <p>仅列出能确认由你发起、且你在原群的成员身份仍有效的运行。重试和委派分别计数。合计覆盖所有页，仅包含已提供的 Token 用量。</p>
        <ButtonGroup>
          <UiButton type="button" onClick={() => onPage(0)} disabled={state === "loading"}>刷新</UiButton>
          <UiButton type="button" onClick={close}>关闭</UiButton>
        </ButtonGroup>
        {state === "loading" ? <p role="status">正在加载任务历史…</p>
          : state === "failed" ? <p role="alert">无法读取任务历史，请刷新重试。</p>
            : <RunPage {...state} onPage={onPage} />}
      </div>
    </Modal>
  );
}

const dateFormat = new Intl.DateTimeFormat("zh-CN", { dateStyle: "medium", timeStyle: "medium" });

export function RunPage({ page, offset, onPage }: {
  page: RunHistory; offset: number; onPage: (offset: number) => void;
}) {
  const pages = Math.ceil(page.totalRuns / RUN_PAGE_SIZE);
  return <>
    <dl className="account-runs-summary">
      <div><dt>运行总数</dt><dd>{page.totalRuns}</dd></div>
      <div><dt>已知 Token</dt><dd>{page.knownTokens ?? "未提供"}</dd></div>
      <div><dt>用量未提供</dt><dd>{page.unknownRuns}</dd></div>
    </dl>
    {pages > 1 && <div className="account-line">
      <span role="status">第 {offset / RUN_PAGE_SIZE + 1} / {pages} 页</span>
      <ButtonGroup>
        <UiButton type="button" disabled={!offset} onClick={() => onPage(offset - RUN_PAGE_SIZE)}>上一页</UiButton>
        <UiButton type="button" disabled={offset + RUN_PAGE_SIZE >= page.totalRuns} onClick={() => onPage(offset + RUN_PAGE_SIZE)}>下一页</UiButton>
      </ButtonGroup>
    </div>}
    {!page.totalRuns ? <p role="status">暂无可显示的任务</p> : (
      <div className="account-run-list" tabIndex={0} role="region" aria-label="运行明细">
        {page.runs.map(run => {
          const date = new Date(run.createdAt);
          return (
            <article key={run.runId} aria-label={`运行 ${run.runId}`}>
              <div className="account-line">
                <strong>{run.groupName} · {run.agentName}</strong>
                <Status status={run.status} />
              </div>
              <dl>
                <dt>运行 ID</dt><dd>{run.runId}</dd>
                <dt>创建时间</dt>
                <dd>{Number.isFinite(date.getTime()) ? <time dateTime={date.toISOString()}>{dateFormat.format(date)}</time> : "未提供"}</dd>
                <dt>Token</dt><dd>{run.tokens ?? "未提供"}</dd>
              </dl>
            </article>
          );
        })}
      </div>
    )}
  </>;
}
