import { parseMessageContent } from "../chat/messageContent";
import type { Member, Message } from "../types";

export type MarketingMarker =
  | { kind: "campaign"; campaignId: string }
  | { kind: "internal"; campaignId: string; stage: string };

export function parseMarketingMarker(content: string): MarketingMarker | null {
  if (!content.includes("[[MARKETING_") && !content.trimStart().startsWith("{")) return null;
  const document = parseMessageContent(content);
  const finals = document?.parts.filter(part => part.channel === "final");
  if (finals && finals.length !== 1) return null;
  const plain = (finals?.[0]?.text ?? content).trim();
  const campaign = plain.match(/^\[\[MARKETING_CAMPAIGN:([\w-]+)\]\]$/);
  if (campaign) return { kind: "campaign", campaignId: campaign[1] };
  const internal = plain.match(/^\[\[MARKETING_INTERNAL:([\w-]+):(planning|writing|revising)\]\]$/);
  if (internal) return { kind: "internal", campaignId: internal[1], stage: internal[2] };
  return null;
}

export const retiredCardNotice = "此历史卡片已停用。";

// Human messages and examples are ordinary text, even if they quote a valid card.
export function isRetiredCard(message: Message, sender?: Member) {
  return message.status === "completed" && sender?.groupId === message.groupId &&
    (sender.kind === "agent" || sender.kind === "chatbot") && !!parseMarketingMarker(message.content);
}
