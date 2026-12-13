import { useEffect, useState } from "react";
import { api } from "../api";
import { UiButton, ButtonGroup } from "../components/ui";
import { titles, type InboxItem } from "./inbox";

export type NoticeTarget = {
  id: string;
  groupId: string;
  messageId: string | null;
  runId: string | null;
  actor: string;
  body: string;
  status: string;
  createdAt: number;
};

export function NoticeDetail({ item, onBack }: { item: InboxItem; onBack: () => void }) {
  const [result, setResult] = useState<{ id: string; value: NoticeTarget | null }>();
  useEffect(() => {
    let cancelled = false;
    const unavailable = () => {
      if (!cancelled) setResult({ id: item.id, value: null });
    };
    api.notificationTarget(item.id).then((res: NoticeTarget) => {
      if (cancelled) return;
      const idOk = res.id === item.id;
      const groupOk = res.groupId === item.groupId;
      const runOk = (res.runId ?? null) === (item.runId ?? null);
      const msgOk = (res.messageId ?? null) === (item.messageId ?? null);
      if (idOk && groupOk && runOk && msgOk) setResult({ id: item.id, value: res });
      else unavailable();
    }).catch(unavailable);
    return () => {
      cancelled = true;
    };
  }, [item.id, item.groupId, item.runId, item.messageId]);

  const target = result?.id === item.id ? result.value : undefined;
  return (
    <section aria-label={titles[item.kind]}>
      <h2>{titles[item.kind]}</h2>
      {target === undefined && <p>加载中…</p>}
      {target === null && <p role="alert">通知目标暂不可用</p>}
      {target && (
        <div>
          <p>{target.actor}</p>
          <p>{item.groupName}</p>
          <p>{new Date(target.createdAt).toLocaleString()}</p>
          <p>{target.messageId ?? target.runId}</p>
          <p className="notice-text">{target.body || "暂无公开答复"}</p>
        </div>
      )}
      <ButtonGroup align="start">
        <UiButton onClick={onBack}>返回通知列表</UiButton>
      </ButtonGroup>
    </section>
  );
}
