import { useEffect, useState } from "react";
import type { Acceptance } from "../types";
import { VersionDecision } from "./VersionDecision";
import { ReviewActions } from "./ReviewActions";
import { api } from "../api";
import { UiButton, ButtonGroup } from "../components/ui";
import { titles, type InboxItem } from "./inbox";

export type NoticeTarget = {
  id: string;
  groupId: string;
  messageId: string | null;
  runId: string | null;
  version?: { record: Acceptance; senderMemberId: string };
  actor: string;
  objectId?: string | null;
  decisionId?: string | null;
  body: string;
  status: string;
  createdAt: number;
};

export function NoticeDetail({ item, onBack, onSettled }: { item: InboxItem; onBack: () => void; onSettled: (ok: boolean) => void }) {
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
      const objectOk = (res.objectId ?? null) === (item.objectId ?? null);
      if (idOk && groupOk && runOk && msgOk && objectOk) setResult({ id: item.id, value: res });
      else unavailable();
    }).catch(unavailable);
    return () => {
      cancelled = true;
    };
  }, [item.objectId, item.id, item.groupId, item.runId, item.messageId]);

  const target = result?.id === item.id ? result.value : undefined;
  return (
    <section aria-label={titles[item.kind]}>
      <h2>{titles[item.kind]}</h2>
      {target === undefined && <p>加载中…</p>}
      {target === null && <p role="alert">通知目标暂不可用</p>}
      {target && (
        <div>
          <p>{target.actor}</p>
          {item.kind === "login_expired" && <p>请联系运行主机的管理员，确认对应 CLI 已重新登录。</p>}
          <p>{item.groupName}</p>
          <p>{new Date(target.createdAt).toLocaleString()}</p>
          <p>{target.objectId ?? target.messageId ?? target.runId}</p>
          {item.kind === "version_acceptance" && target.status === item.kind
            && target.version && target.objectId === target.version.record.versionId
            ? <VersionDecision key={target.version.record.reportId} {...target.version} onSettled={onSettled} />
            : <p className="notice-text">{target.body || "暂无公开答复"}</p>}
        </div>
      )}
      {item.kind === "question" && target && <p>请在原项目群中回复这条问题。</p>}
      {item.kind === "review" && target?.status === "awaiting_review" && target.runId &&
        <ReviewActions key={target.runId} target={{ kind: "review", runId: target.runId }} onSettled={onSettled} />}
      {item.kind === "goal_acceptance" && target?.status === item.kind && target.objectId && target.decisionId &&
        <ReviewActions key={target.decisionId}
          target={{ kind: "goal", goalId: target.objectId, decisionId: target.decisionId }} onSettled={onSettled} />}
      <ButtonGroup align="start">
        <UiButton onClick={onBack}>返回通知列表</UiButton>
      </ButtonGroup>
    </section>
  );
}
