import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api } from "../api";
import { ButtonGroup, Modal, PageShell, UiButton } from "../components/ui";
import { titles, unread, type InboxItem } from "./inbox";
import { NoticeDetail } from "./NoticeDetail";
import "./inbox.css";

export function NotificationCenter() {
  const [items, setItems] = useState<InboxItem[]>([]);
  const [open, toggle] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const generation = useRef(0);
  const writing = useRef(false);
  const [selected, select] = useState<string>();
  const detail = items.find(item => item.id === selected);
  const pending = unread(items);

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
  }, []);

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
      onClick={() => { select(undefined); toggle(true); void refresh(); }}>
      通知中心{pending.length > 0 && <span aria-label={pending.length + " 条未读"}>{pending.length}</span>}
    </UiButton>
    {open && createPortal(<Modal title="通知中心" onClose={() => toggle(false)}>
      <PageShell className="personal-inbox" density="compact">
        {detail ? <NoticeDetail key={detail.id} item={detail} onBack={() => select(undefined)} /> : <>
        <ButtonGroup align="start">
          <UiButton disabled={busy} onClick={() => void refresh()}>刷新通知</UiButton>
          <UiButton disabled={busy || !pending.length} onClick={() => void refresh(pending)}>全部已读</UiButton>
        </ButtonGroup>
        {failed ? <p role="alert">无法读取通知，请检查会话后重试。</p>
          : <p>{busy && !items.length ? "正在读取通知…" : items.length ? pending.length + " 条未读 · 最近 " + items.length + " 条" : "暂无通知"}</p>}
        <ol>
          {items.map(item => <li key={item.id} data-read={item.read}>
            <strong>{titles[item.kind]}</strong>
            <p>{item.groupName} · {item.kind === "mention" ? "消息 " + item.messageId : "运行 " + item.runId}</p>
            <time>{new Date(item.createdAt).toLocaleString()}</time>
            <ButtonGroup align="start">
              <UiButton onClick={() => select(item.id)}>{item.kind === "mention" ? "查看消息" : "查看运行"}</UiButton>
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
