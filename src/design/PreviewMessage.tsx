import { partsToPlainText, projectContentForList } from "../chat/messageContent";
import type { Member, Message, TaskRun } from "../types";

export const AVATAR_TONES = ["", "a", "b", "c"];
export function timeLabel(ts: number): string {
  return new Intl.DateTimeFormat("zh-CN", { hour: "2-digit", minute: "2-digit" }).format(ts);
}

export function dayLabel(ts: number): string {
  const d = new Date(ts);
  return `${d.getMonth() + 1} 月 ${d.getDate()} 日`;
}

export function roleLabel(member: Member | undefined): string {
  if (!member) return "";
  if (member.roleDescription === "owner") return "群主";
  return member.roleDescription || member.adapter || "";
}

function renderContent(content: string, members: Member[]) {
  const names = members.map((m) => m.displayName).filter(Boolean);
  if (names.length === 0) return content;
  const pattern = new RegExp(`@(${names.map((n) => n.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})`, "g");
  const parts = content.split(pattern);
  const out: React.ReactNode[] = [];
  let buffer = "";
  for (let i = 0; i < parts.length; i += 1) {
    if (i % 2 === 0) {
      buffer += parts[i];
    } else {
      if (buffer) out.push(buffer);
      buffer = "";
      out.push(
        <span className="mention" key={`m-${i}`}>
          @{parts[i]}
        </span>,
      );
    }
  }
  if (buffer) out.push(buffer);
  return out.length ? out : content;
}

const SETTLED_STATUS: Record<string, string> = {
  completed: "已完成", failed: "失败", cancelled: "已取消", interrupted: "已中断",
  awaiting_review: "待审阅", changes_requested: "需修改",
};

type Props = {
  message: Message;
  members: Member[];
  run?: TaskRun;
  viewerMemberId: string | null;
  onOpenRun?: (run: TaskRun) => void;
  onSelectMessage?: () => void;
  onReview?: (run: TaskRun, decision: "approved" | "rejected") => void;
  onCopy?: () => void;
  recorded?: { thinking: string; artifact: string };
};

/** Presentation shared by the live workbench and the offline player. */
export function PreviewMessage({ message, members, run, viewerMemberId, onOpenRun, onSelectMessage, onReview, onCopy, recorded }: Props) {
  const senderIdx = members.findIndex((m) => m.id === message.senderMemberId);
  const sender = members[senderIdx];
  const own = message.senderMemberId === viewerMemberId;
  const streaming = message.status === "streaming" || run?.status === "running" || run?.status === "queued";
  const avatarTone = own ? "you" : AVATAR_TONES[(senderIdx % 3) + 1] || "a";
  const displayText = partsToPlainText(projectContentForList(message.content).content);
  return (
    <article className={`message${own ? " user" : ""}`} data-msg-id={message.id}>
      <div className={`avatar ${avatarTone}`}>{sender?.displayName.slice(0, 1) ?? "?"}</div>
      <div className="messageBody">
        <div className="messageMeta">
          <strong>{sender?.displayName ?? "已移除成员"}</strong>
          <small>{roleLabel(sender)}</small>
          {sender?.adapter && <span className="tag">{sender.adapter}</span>}
          <time>{timeLabel(message.createdAt)}</time>
        </div>
        <div className="bubble" style={onSelectMessage ? { cursor: "pointer" } : undefined} onClick={onSelectMessage}>
          {recorded ? (
            (recorded.thinking || recorded.artifact) && <details className="disclosure">
              <summary>分析与执行过程</summary>
              {recorded.thinking && <pre>{recorded.thinking}</pre>}
              {recorded.artifact && <pre>{recorded.artifact}</pre>}
            </details>
          ) : message.hasThinking && (
            <button type="button" className="disclosure" title="执行摘要">
              ▸ 分析与执行过程
              <span style={{ float: "right", color: "var(--faint)" }}>{streaming ? "进行中…" : "已完成"}</span>
            </button>
          )}
          <p>{renderContent(displayText || (streaming ? "…" : ""), members)}</p>
          {(streaming || run) && (
            <div className="runLine">
              <span className="dot" />
              {streaming ? <>
                {run?.status === "queued" ? "排队中" : "运行中"}
                {run?.phase && <span>· {run.phase}</span>}
                <div className="track"><i /></div>
              </> : run && <>
                {SETTLED_STATUS[run.status] ?? run.status}
                <span>·</span> {timeLabel(run.completedAt ?? message.createdAt)}
                {run.reviewStatus && <span style={{ marginLeft: "auto" }}>
                  {run.reviewStatus === "approved" ? "✓ 已审阅" : run.reviewStatus === "pending" ? "等待审阅" : "已退回"}
                </span>}
              </>}
              {run && onOpenRun && <button type="button" style={{ color: "var(--dim)", fontSize: 9, marginLeft: "auto" }}
                onClick={(event) => { event.stopPropagation(); onOpenRun(run); }}>查看详情 ↗</button>}
            </div>
          )}
          {run?.errorMessage && recorded && <pre>{run.errorMessage}</pre>}
        </div>
        {!own && !streaming && onReview && (
          <div className="messageTools">
            <button type="button" onClick={() => { if (run) onReview(run, "approved"); }}>✓ 通过审阅</button>
            <button type="button" onClick={() => { if (run) onReview(run, "rejected"); }}>↺ 要求修改</button>
            <button type="button">↩ 引用</button>
            <button type="button" onClick={() => { void navigator.clipboard?.writeText(displayText); onCopy?.(); }}>▢ 复制</button>
          </div>
        )}
      </div>
    </article>
  );
}
