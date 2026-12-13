import { MessageHandoffs } from "./MessageHandoffs";
import type { CollaborationCard, GroupState, Member, Message } from "../types";

const scopes = {
  conversation: "会话", experience: "经验", memory: "记忆", roadmap: "路线图", version: "版本", tasks: "任务",
};
const statuses = { pending: "等待授权", accepted: "已授权", rejected: "已拒绝", unavailable: "不可用" };

function validText(value: unknown, max: number) {
  return typeof value === "string" && value.length <= max * 2 && value.trim() !== "" && [...value].length <= max;
}

interface Props {
  cards?: CollaborationCard[];
  groupId: string;
  message: Message;
  user: boolean;
}

// Group names are display text. Only the current group's projection can
// associate one request with one local, completed message.
export function Collaboration({ cards, groupId, message, user }: Props) {
  if (!Array.isArray(cards) || !groupId || message.groupId !== groupId || !message.id || message.status !== "completed") return null;
  const matches = cards.filter(card => card?.messageId === message.id);
  const card = matches[0];
  if (matches.length !== 1 || !validText(card.id, 128) || cards.some(other => other !== card && other?.id === card.id) ||
      ("groupId" in card && card.groupId !== groupId) ||
      (card.direction !== "incoming" && (card.direction !== "outgoing" || user)) ||
      !validText(card.scope, 20) || !Object.hasOwn(scopes, card.scope) ||
      !validText(card.status, 20) || !Object.hasOwn(statuses, card.status) ||
      !validText(card.peerName, 128) || !validText(card.question, 500) ||
      (card.status === "accepted" && !validText(card.summary, 2000))) return null;

  return (
    <div className="chat-handoff chat-collaboration" role="group" aria-label="跨群协作卡片">
      <div className="collaboration-head">
        <span>跨群协作 · {card.direction === "outgoing" ? "发往" : "来自"} {card.peerName}</span>
        <strong data-status={card.status}>{statuses[card.status]}</strong>
      </div>
      <dl>
        <dt>请求范围</dt><dd>{scopes[card.scope]}</dd>
        <dt>问题</dt><dd>{card.question}</dd>
        {card.status === "accepted" && <><dt>授权摘要</dt><dd>{card.summary}</dd></>}
      </dl>
    </div>
  );
}

export type CardProps = {
  state?: Pick<GroupState, "group" | "handoffs" | "collaborations"> | null;
  members: Member[];
  message: Message;
};

export function MessageContext({ state, members, message }: CardProps) {
  if (!state) return null;
  return <>
    {Array.isArray(state.handoffs) && <MessageHandoffs message={message} members={members} handoffs={state.handoffs} />}
    <Collaboration cards={state.collaborations} groupId={state.group.id} message={message}
      user={members.some(m => m.id === message.senderMemberId && m.kind === "user")} />
  </>;
}

export function CollaborationGuide() {
  return (
    <div className="collaboration-guide">
      <p>在需求中写出你能访问的目标群的完整群名、所需范围和具体问题。同名群请用群 ID 区分。</p>
      <p>每次请求一个范围，可选{Object.values(scopes).join("、")}。</p>
      <blockquote>请向「设计讨论组」了解路线图，下个版本优先改进什么？</blockquote>
      <p>Agent 会判断是否发起请求。目标群管理员 Agent 决定是否分享，双方通过消息下的协作卡片查看状态和授权摘要。</p>
    </div>
  );
}
