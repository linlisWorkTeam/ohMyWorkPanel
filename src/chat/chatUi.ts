import type { GroupState, Member, Message, TaskRun } from "../types";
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

// Streamed deltas can reach the view before server-side final projection.
// Suppress protocol lines only. The delivery card always loads its data by run ID.
function hideControlLines(text: string) {
  let fence = "";
  return text.split("\n").filter(line => {
    const marker = line.match(/^ {0,3}(`{3,}|~{3,})(.*)\r?$/);
    if (marker) {
      if (!fence) fence = marker[1];
      else if (marker[1].startsWith(fence) && !marker[2].trim()) fence = "";
    }
    return fence || !/^ {0,3}!(?:delivery|rework|version|git|ask|roadmap|wave-plan|wave-check|precheck|goal-plan|goal-change|knowledge)(?:\s|$)/.test(line);
  }).join("\n");
}

function hasReport(text: string) {
  return /!(delivery|version|git|ask|roadmap|wave-plan|wave-check|precheck|goal-plan|goal-change|knowledge)/.test(text);
}

const knowledgeTarget = /^(请(?:修改|删除)项目知识) \S+ \d+(?=\r?\n[\s\S]*\S)/;

const lookupControl = "!context-read";

// A partial lookup can arrive before a run refresh. Hide the whole affected
// channel, including any JSON on following lines, even for a malformed request.
function lookupFragment(text: string, streaming: boolean) {
  return text.split("\n").some(line => {
    const start = line.trimStart();
    return start.startsWith(lookupControl) || (streaming && start !== "" && lookupControl.startsWith(start));
  });
}

function possibleLookup(message: Message) {
  return message.content.includes(message.status === "streaming" ? "!" : lookupControl);
}

function visibleOutput(message: Message, sender: Member | undefined, lookedUp: boolean) {
  const { content } = message;
  if (!message.parentRunId && sender?.kind === "user" && knowledgeTarget.test(content)) {
    return { ...message, content: content.replace(knowledgeTarget, "$1") };
  }
  if (sender?.kind === "user") return message;
  const rework = content.includes("!rework");
  const scanLookup = (message.parentRunId || sender) && possibleLookup(message);
  const report = rework || (message.parentRunId && hasReport(content));
  if (!lookedUp && !scanLookup && !report) return message;

  const doc = parseMessageContent(content);
  const fragment = (text: string) => lookupFragment(text, message.status === "streaming");
  const control = scanLookup && (doc ? doc.parts.some(part => fragment(part.text)) : fragment(content));
  if (!lookedUp && !control && !report) return message;
  const finalOnly = lookedUp || control || rework;
  if (doc) {
    if (finalOnly) doc.parts = doc.parts.filter(part =>
      part.channel === "final" && !(control && fragment(part.text)));
    for (const part of doc.parts) {
      if (part.channel === "final") part.text = hideControlLines(part.text);
    }
  }
  return {
    ...message, content: doc ? JSON.stringify(doc) : control ? "" : hideControlLines(content),
    ...(finalOnly ? { hasThinking: false, hasArtifact: false } : {}),
  };
}

export function messagesForDisplay(
  messages: Message[], members: Member[], reworks?: GroupState["reworks"], runs: TaskRun[] = [],
): Message[] {
  const decisions = new Set(runs.filter(run => reworks?.[run.id]?.decision).map(run => run.outputMessageId));
  const reads = runs.filter(run => run.contextReads?.length);
  const readOutputs = new Set(reads.map(run => run.outputMessageId));
  const readRuns = new Set(reads.map(run => run.id));
  if (!decisions.size && !reads.length && !messages.some(m => possibleLookup(m) || m.content.startsWith("[引用消息 ") ||
    knowledgeTarget.test(m.content) || m.content.includes("!rework") || (m.parentRunId && (hasReport(m.content) || reworks?.[m.parentRunId]?.decision)))) {
    return messages;
  }
  const senders = new Map(members.map(m => [m.id, m]));
  const authors = new Map(messages.map(m => [m.id, senders.get(m.senderMemberId)?.displayName]));
  return messages.map(message => {
    if (decisions.has(message.id) || (message.parentRunId && reworks?.[message.parentRunId]?.decision)) {
      return { ...message, content: "管理员决策", hasThinking: false, hasArtifact: false };
    }
    const lookedUp = readOutputs.has(message.id) || (!!message.parentRunId && readRuns.has(message.parentRunId));
    const visible = visibleOutput(message, senders.get(message.senderMemberId), lookedUp);
    const content = displayReply(visible.content, id => authors.get(id));
    return content === visible.content ? visible : { ...visible, content };
  });
}

/** Approximate first unread row when only unreadCount is known. */
export function firstUnreadIndex(messageCount: number, unreadCount: number): number {
  if (unreadCount <= 0 || messageCount <= 0) return -1;
  return Math.max(0, messageCount - unreadCount);
}
