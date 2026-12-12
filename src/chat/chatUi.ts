import type { Member, Message } from "../types";
import { parseMessageContent } from "./messageContent";

/** Distance from bottom (px) counted as "stuck to bottom". */
export const BOTTOM_THRESHOLD_PX = 80;

export function isNearBottom(
  scrollTop: number,
  scrollHeight: number,
  clientHeight: number,
  threshold = BOTTOM_THRESHOLD_PX,
): boolean {
  return scrollHeight - scrollTop - clientHeight < threshold;
}

/** Historical agent replies stay collapsed; live streams stay open. */
export function agentReplyDefaultOpen(streaming: boolean): boolean {
  return streaming;
}

export function previewAgentReply(text: string, maxLen = 48): string {
  const trimmed = text.replace(/\s+/g, " ").trim();
  if (!trimmed) return "Agent 答复";
  if (trimmed.length <= maxLen) return trimmed;
  return `${trimmed.slice(0, maxLen)}…`;
}

export type ReplyQuote = { id: string; author: string; excerpt: string };

export function quoteForMessage(
  message: Pick<Message, "id" | "status" | "content">,
  sender?: Pick<Member, "kind" | "displayName">,
): ReplyQuote | null {
  if (message.status !== "completed" || (sender?.kind !== "agent" && sender?.kind !== "chatbot")) return null;
  const doc = parseMessageContent(message.content);
  const text = doc ? doc.parts.find(p => p.channel === "final")?.text ?? "" : message.content;
  if (!text.trim()) return null;
  return { id: message.id, author: sender.displayName, excerpt: previewAgentReply(text, 80) };
}

/** Only the reference travels with the user's request. The server resolves the visible result. */
export function formatQuotePrefix(messageId: string): string {
  return `[引用消息 ${messageId}]\n`;
}

const replyMarker = /^\[引用消息 ([^\s[\]]{1,128})\]\r?\n/u;

/** Edit only the request body and preserve its linked result. */
export function splitReply(content: string) {
  const prefix = content.match(replyMarker)?.[0] ?? "";
  return { prefix, body: content.slice(prefix.length) };
}

export function displayReply(content: string, authorOf: (messageId: string) => string | undefined): string {
  return content.replace(replyMarker, (_, id) => {
    const author = authorOf(id);
    return author ? `引用 ${author} 的消息\n` : "引用了较早的消息\n";
  });
}

export function messagesForDisplay(messages: Message[], members: Member[]): Message[] {
  if (!messages.some(m => m.content.startsWith("[引用消息 "))) return messages;
  const names = new Map(members.map(m => [m.id, m.displayName]));
  const authors = new Map(messages.map(m => [m.id, names.get(m.senderMemberId)]));
  return messages.map(message => {
    const content = displayReply(message.content, id => authors.get(id));
    return content === message.content ? message : { ...message, content };
  });
}

/** Approximate first unread row when only unreadCount is known. */
export function firstUnreadIndex(messageCount: number, unreadCount: number): number {
  if (unreadCount <= 0 || messageCount <= 0) return -1;
  return Math.max(0, messageCount - unreadCount);
}
