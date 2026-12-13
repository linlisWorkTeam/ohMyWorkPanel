import { holdsSlot, validDepth } from "./queueAccess";
import { MessageHandoffs } from "./MessageHandoffs";
import type { CollaborationCard, GroupState, Member, Message } from "../types";

const scopes = {
  conversation: "会话", experience: "经验", memory: "记忆", roadmap: "路线图", version: "版本", tasks: "任务",
};
const statuses = {
  pending: "等待授权", accepted: "已授权", rejected: "已拒绝", unavailable: "不可用",
  forwarded: "转询中", retrying: "等待重试", manual: "待人工处理", ended: "已结束",
};
export const priorityNames = { high: "高优先级", normal: "普通优先级", low: "低优先级", resume: "协作恢复" };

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
export function findRequest(cards: CollaborationCard[] | undefined, groupId: string, messageId: string, user = false) {
  if (!Array.isArray(cards) || !groupId || !validText(messageId, 128)) return null;
  const matches = cards.filter(card => card?.messageId === messageId);
  const card = matches[0];
  if (matches.length !== 1 || !validText(card.id, 128) || cards.some(other => other !== card && other?.id === card.id) ||
      ("groupId" in card && card.groupId !== groupId) ||
      (card.direction !== "incoming" && (card.direction !== "outgoing" || user)) ||
      !validText(card.scope, 20) || !Object.hasOwn(scopes, card.scope) ||
      !validText(card.status, 20) || !Object.hasOwn(statuses, card.status) ||
      !validText(card.peerName, 128) || !validText(card.question, 500) ||
      !validDepth(card) || (card.status === "accepted" && !validText(card.summary, 2000))) return null;
  return card;
}

export function Collaboration({ cards, groupId, message, user }: Props) {
  if (message.groupId !== groupId || message.status !== "completed") return null;
  const card = findRequest(cards, groupId, message.id, user);
  return card && <RequestCard card={card} />;
}

export function RequestCard({ card, inQueue = false }: { card: CollaborationCard; inQueue?: boolean }) {
  const outgoing = card.direction === "outgoing";
  const retry = card.nextRetryAt;
  const mode = holdsSlot(card) ? "等待答复，保留执行位"
    : card.waitMode === "yield" ? "已让位" : "已释放执行位";
  const priority = card.priority === "high" || card.priority === "low" ? card.priority : "normal";
  return (
    <div className="chat-handoff chat-collaboration" role="group" aria-label="跨群协作卡片">
      <div className="collaboration-head">
        <span>跨群协作 · {card.direction === "outgoing" ? "发往" : "来自"} {card.peerName}</span>
        <strong data-status={card.status}>{statuses[card.status]}</strong>
      </div>
      <dl>
        <dt>协作层级</dt><dd>第 {card.depth ?? 1} 层</dd>
        {card.status === "forwarded" && <>
          <dt>转询进度</dt><dd>接收群正在转询。收到答复后，仍需该群管理员决定是否分享。</dd>
        </>}
        <dt>请求范围</dt><dd>{scopes[card.scope]}</dd>
        <dt>问题</dt><dd>{card.question}</dd>
        {(card.waitMode != null || card.holding != null || card.priority != null || card.attempt != null) && (
          <>
            <dt>发起群安排</dt><dd>{mode}</dd>
            <dt>接收群安排</dt><dd>{priorityNames[priority]}</dd>
            {typeof card.attempt === "number" && Number.isSafeInteger(card.attempt) && card.attempt > 0 &&
              <><dt>请求次数</dt><dd>第 {card.attempt} 次请求</dd></>}
          </>
        )}
        {card.status === "retrying" && typeof retry === "number" && retry > 0 && retry < 8.64e15 &&
          <><dt>下次请求</dt><dd>{new Date(retry).toLocaleString()}</dd></>}
        {card.status === "manual" && !inQueue && <>
          <dt>后续处理</dt><dd>{outgoing ? "发起人或管理者可在「管理队列」中处理。" : "等待发起群决定。"}</dd>
        </>}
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
      <p>在需求中按顺序写出每个参与群的完整群名、所需范围和具体问题。同名群请用群 ID 区分。你需要能访问这些群。</p>
      <p>每次请求一个范围，可选{Object.values(scopes).join("、")}。</p>
      <blockquote>请向「设计讨论组」了解路线图，必要时再询问「研发组」。下个版本优先改进什么？</blockquote>
      <p>每进入一个群算一层，最多三层，不能绕回已访问的群。转询沿用原问题和范围，每一层分别决定是否向上一群分享摘要。</p>
      <p>发起 Agent 决定是否请求及是否让位。目标群管理员 Agent 决定优先级和是否分享，双方可在消息下查看协作卡片和授权摘要。</p>
      <p>ChatBot 可以发起请求。即使是聊天群的默认响应者，它也不能批准向其他群分享信息。</p>
      <p>明确拒绝后请求结束。暂时忙碌或排队超时会自动重试一次，仍无答复时请在「管理队列」处理。</p>
    </div>
  );
}
