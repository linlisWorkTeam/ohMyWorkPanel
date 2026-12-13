import { Fragment } from "react";
import type { HandoffCard, Member, Message } from "../types";
import "./messageHandoffs.css";

const fields = [
  ["objective", "目标"],
  ["completed", "完成工作"],
  ["paths", "修改路径"],
  ["decisions", "技术决策"],
  ["verification", "验证结果"],
  ["openIssues", "遗留问题"],
  ["nextSteps", "下一步注意事项"],
] as const;

const reasons = {
  declined: "发送方判断无需交接",
  missing: "缺少交接信息",
  invalid: "交接字段不合格",
};

const transferNotice = "项目管理员已改派，以下是本次 A2A 交接记录。";

function projectDetails(values: NonNullable<HandoffCard["fields"]>, createdAt?: number) {
  const split = "\n记忆维护：";
  const offset = values.nextSteps.lastIndexOf(split);
  const date = new Date(createdAt ?? NaN);
  if (!values.nextSteps.startsWith("目标：") || offset < 0 || !Number.isFinite(date.getTime())) return null;
  const goals = values.nextSteps.slice("目标：".length, offset);
  const memory = values.nextSteps.slice(offset + split.length);
  if (!goals.trim() || !memory.trim()) return null;
  return (
    <dl>
      <dt>交接时间</dt><dd><time dateTime={date.toISOString()}>{date.toLocaleString("zh-CN")}</time></dd>
      <dt>进度</dt><dd>{values.completed}</dd>
      <dt>待办</dt><dd>{values.openIssues}</dd>
      <dt>版本</dt><dd>{values.verification}</dd>
      <dt>目标</dt><dd>{goals}</dd>
      <dt>已确认决策</dt><dd>{values.decisions}</dd>
      <dt>记忆维护</dt><dd>{memory}</dd>
    </dl>
  );
}

// Message text is never a source of cards, even when it contains a copied A2A instruction.
export function MessageHandoffs({ message, handoffs, members }: {
  message: Pick<Message, "id" | "senderMemberId"> & Partial<Pick<Message, "content" | "createdAt" | "status" | "parentRunId">>;
  handoffs?: HandoffCard[];
  members: Pick<Member, "id" | "displayName">[];
}) {
  if (!handoffs?.length) return null;
  const name = (id: string) => members.find(member => member.id === id)?.displayName;
  return handoffs.map(card => {
    if (card.sourceMessageId !== message.id || card.sourceMemberId !== message.senderMemberId) return null;
    const values = card.fields;
    const delivered = card.status === "delivered" && values &&
      fields.every(([key]) => typeof values[key] === "string" && values[key].trim());
    const transfer = delivered && message.status === "completed" && message.parentRunId == null &&
      message.content === transferNotice && values.objective === "项目管理员交接" && values.paths === "无"
      ? projectDetails(values, message.createdAt) : null;
    const identity = (id: string) => name(id) ?? (transfer ? `已移除成员（${id}）` : "已移除成员");
    const fromTo = `${identity(card.sourceMemberId)} → ${identity(card.targetMemberId)}`;
    return (
      <div className="chat-handoff" role="group" aria-label={transfer ? "项目管理员交接" : "交接卡片"} key={card.targetMemberId}>
        {delivered ? (
          <details open>
            <summary><strong>{transfer ? "项目管理员交接" : "已交接"}</strong>{fromTo}</summary>
            {transfer ?? <dl>
              {fields.map(([key, label]) => (
                <Fragment key={key}><dt>{label}</dt><dd>{values[key]}</dd></Fragment>
              ))}
            </dl>}
          </details>
        ) : (
          <div className="chat-handoff-notice">
            <strong>未交接</strong>{fromTo}
            <div>{reasons[card.status === "delivered" ? "invalid" : card.status]}，接收方可继续执行。</div>
          </div>
        )}
      </div>
    );
  });
}
