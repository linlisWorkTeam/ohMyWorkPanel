import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api } from "../api";
import { ButtonGroup, Icon, Modal, PageShell, UiButton } from "../components/ui";
import { destination, titles, unread, type InboxItem } from "./inbox";
import { NoticeDetail } from "./NoticeDetail";
import { useResourceNotices } from "./ResourceNotices";
import { useSignals } from "./useSignals";
import "./inbox.css";

export function NotificationCenter({ isAdmin }: { isAdmin: boolean }) {
  const resources = useResourceNotices(isAdmin);
  const observe = useSignals(resources.alarms, resources.sampled);
  const [items, setItems] = useState<InboxItem[]>([]);
  const [open, toggle] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const generation = useRef(0);
  const writing = useRef(false);
  const [outcome, report] = useState("");
  const [selected, select] = useState<string>();
  const detail = items.find(item => item.id === selected);
  const pending = unread(items);
  const count = pending.length + resources.count;

  const refresh = useCallback(async (ids?: string[]) => {
    if (writing.current) return;
    const request = ++generation.current;
    writing.current = !!ids;
    setBusy(true);
    try {
      const next = ids ? await api.readNotifications(ids) : await api.listNotifications();
      if (request !== generation.current) return;
      setItems(next);
      setFailed(false);
      observe(next);
    } catch {
      if (request !== generation.current) return;
      setItems([]);
      setFailed(true);
    } finally {
      if (request === generation.current) {
        writing.current = false;
        setBusy(false);
      }
    }
  }, [observe]);

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    async function poll() {
      await refresh();
      if (!stopped) timer = setTimeout(poll, 20_000);
    }
    void poll();
    return () => {
      stopped = true;
      generation.current++;
      clearTimeout(timer);
    };
  }, [refresh]);

  return <>
    <UiButton className="inbox-entry" title="通知中心" aria-label="通知中心" aria-haspopup="dialog"
      onClick={() => { report(""); select(undefined); toggle(true); void refresh(); }}>
      <Icon name="bell" />通知中心{count > 0 && <span aria-label={count + " 条未读"}>{count}</span>}
    </UiButton>
    {open && createPortal(<Modal title="通知中心" onClose={() => toggle(false)}>
      <PageShell className="personal-inbox" density="compact">
        {outcome && <p role="status">{outcome}</p>}
        {detail ? <NoticeDetail key={detail.id} item={detail} onBack={() => select(undefined)}
          onSettled={ok => {
            report(ok ? "审批决定已提交。" : "无法确认审批结果，请刷新后查看当前状态。");
            select(current => current === detail.id ? undefined : current);
            void refresh();
          }} /> : <>
        <ButtonGroup align="start">
          <UiButton disabled={busy} onClick={() => void refresh()}>刷新通知</UiButton>
          <UiButton disabled={busy || !count} onClick={() => {
            resources.mark();
            if (pending.length) void refresh(pending);
          }}>全部已读</UiButton>
        </ButtonGroup>
        {resources.panel}
        {failed ? <p role="alert">无法读取通知，请检查会话后重试。</p>
          : <p>{busy && !items.length ? "正在读取通知…" : items.length ? pending.length + " 条未读 · 最近 " + items.length + " 条" : "暂无个人通知"}</p>}
        <ol>
          {items.map(item => <li key={item.id} data-read={item.read}>
            <strong>{titles[item.kind]}</strong>
            <p>{item.groupName} · {destination(item)[1]}</p>
            <time>{new Date(item.createdAt).toLocaleString()}</time>
            <ButtonGroup align="start">
              <UiButton onClick={() => { report(""); select(item.id); }}>
                {destination(item)[0]}</UiButton>
              {item.read ? <span>已读</span> :
                <UiButton disabled={busy} onClick={() => void refresh([item.id])}>标为已读</UiButton>}
            </ButtonGroup>
          </li>)}
        </ol>
        </>}
      </PageShell>
    </Modal>, document.body)}
  </>;
}
