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

// Message text is never a source of cards, even when it contains a copied A2A instruction.
export function MessageHandoffs({ message, handoffs, members }: {
  message: Pick<Message, "id" | "senderMemberId">;
  handoffs?: HandoffCard[];
  members: Pick<Member, "id" | "displayName">[];
}) {
  if (!handoffs?.length) return null;
  const name = (id: string) => members.find(member => member.id === id)?.displayName ?? "已移除成员";
  return handoffs.map(card => {
    if (card.sourceMessageId !== message.id || card.sourceMemberId !== message.senderMemberId) return null;
    const fromTo = `${name(card.sourceMemberId)} → ${name(card.targetMemberId)}`;
    const values = card.fields;
    const delivered = card.status === "delivered" && values && fields.every(([key]) => values[key]?.trim());
    return (
      <div className="chat-handoff" role="group" aria-label="交接卡片" key={card.targetMemberId}>
        {delivered ? (
          <details open>
            <summary><strong>已交接</strong>{fromTo}</summary>
            <dl>
              {fields.map(([key, label]) => (
                <Fragment key={key}><dt>{label}</dt><dd>{values[key]}</dd></Fragment>
              ))}
            </dl>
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
