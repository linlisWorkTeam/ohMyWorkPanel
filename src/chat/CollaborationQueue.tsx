import { ButtonGroup, UiButton } from "../components/ui";
import type { CollaborationCard, GroupState, QueueAction } from "../types";
import { findRequest, RequestCard } from "./Collaboration";
import { activeRequests, canDecide } from "./queueAccess";

type Props = {
  state: GroupState;
  manager: boolean;
  viewerId: string | null;
  submit: (input: Omit<QueueAction, "groupId">) => Promise<void>;
};

// A card remains actionable after its source message has left the chat window.
// Accept only the current outgoing decision, never IDs from the receiving group.
export function CollaborationQueue({ state, manager, viewerId, submit }: Props) {
  const requests = activeRequests(state).filter(card => {
    if (findRequest(state.collaborations, state.group.id, card.messageId) !== card) return false;
    const local = state.messages.find(m => m.id === card.messageId);
    return !local || (local.status === "completed" && local.groupId === state.group.id &&
      !state.members.some(member => member.id === local.senderMemberId && member.kind === "user"));
  });
  const manual = requests.filter(card => card.status === "manual");
  const waiting = requests.filter(card => card.status !== "manual");
  const present = (value?: string): value is string => typeof value === "string" && !!value.trim();
  const controls = (card: CollaborationCard) => {
    const { runId, decisionId, requesterMemberId } = card;
    // A platform admin may initiate a chain without a linked member in an intermediate group.
    const allowed = present(requesterMemberId) ? canDecide({ requesterMemberId }, viewerId, manager)
      : manager && requesterMemberId == null && (card.depth ?? 1) > 1;
    if (!allowed || !present(runId) || !present(decisionId) ||
        manual.some(other => other !== card && (other.runId === runId || other.decisionId === decisionId))) return null;
    return (
      <ButtonGroup align="start">
        <UiButton variant="primary" onClick={() => submit({ action: "collab_retry", runId, decisionId })}>再请求一次</UiButton>
        <UiButton onClick={() => submit({ action: "collab_end", runId, decisionId })}>结束协作</UiButton>
      </ButtonGroup>
    );
  };

  return <>
    {manual.length > 0 && (
      <section aria-label="跨群协作待处理">
        <h3>跨群协作待处理 · {manual.length}</h3>
        <p>自动重试已用完，本次协作不再占用执行位。发起人或管理者可再次发起请求，仍由接收群决定是否授权。</p>
        {manual.map(card => (
          <article key={card.id} className="queue-task">
            <RequestCard card={card} inQueue />
            {controls(card)}
          </article>
        ))}
      </section>
    )}
    {waiting.length > 0 && (
      <section aria-label="跨群协作等待中">
        <h3>跨群协作等待中 · {waiting.length}</h3>
        {waiting.map(card => <RequestCard card={card} key={card.id} inQueue />)}
      </section>
    )}
  </>;
}
