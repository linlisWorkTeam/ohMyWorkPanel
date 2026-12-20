import { parseMessageContent } from "./messageContent";
import type { Member, Message, TaskRun } from "../types";

export function presence(person: Member, ids: ReadonlySet<string> | null) {
  if (person.invitePending) return "邀请未接受";
  if (!person.authUserId) return "未绑定账号";
  if (!ids) return "状态未知";
  return ids.has(person.authUserId) ? "在线" : "离线";
}

// Pull a same-timestamp request ahead of its response without sorting unrelated history.
export function causalMessages(messages: Message[], runs: TaskRun[]) {
  const roots = new Map(runs.map(r => [r.outputMessageId, r.rootMessageId]));
  const byId = new Map(messages.map(m => [m.id, m]));
  const seen = new Set<string>();
  const ordered: Message[] = [];
  for (const message of messages) {
    const chain: Message[] = [];
    let item: Message | undefined = message;
    while (item && item.createdAt === message.createdAt && !seen.has(item.id)) {
      seen.add(item.id);
      chain.push(item);
      item = byId.get(roots.get(item.id) ?? "");
    }
    ordered.push(...chain.reverse());
  }
  return ordered;
}

// Only extract delimited paths and whole SHA-256 values. Never guess a file association.
export function referencesIn(text: string) {
  const values = new Set<string>();
  const pattern = /\b[a-fA-F0-9]{64}\b|`([^`\n]+)`|\]\(([^)\n]+)\)|^(?:[A-Za-z]:[\\/]|\.{0,2}\/)[^\n]+$/gm;
  for (const [raw, code, link] of text.matchAll(pattern)) {
    const value = code ?? link ?? raw;
    if (/^(?:[A-Za-z]:[\\/]|\.{0,2}\/(?!\/)|[a-fA-F0-9]{64}$)/.test(value)) values.add(value);
  }
  return [...values];
}

// Tool output and reasoning never count as a final reply. Some adapters
// produce multiple final parts, including an empty first part.
export function finalText(content: string) {
  const doc = parseMessageContent(content);
  return doc ? doc.parts.filter(part => part.channel === "final").map(part => part.text).join("\n") : content;
}

export function emptyFinal(run?: TaskRun, message?: Message) {
  return !!run && !!message && run.status === "completed" &&
    run.groupId === message.groupId && run.outputMessageId === message.id && !finalText(message.content).trim();
}

export function resultState(message: Message, run?: TaskRun) {
  const failed = run?.status === "failed" || ["failed", "error"].includes(message.status);
  const reviewable = !failed && (run?.status === "completed" || run?.status === "awaiting_review");
  return { failed, reviewable };
}

// Keep the stored receipt intact. A failed output can arrive before the run update.
export function displayedRun(run: TaskRun | undefined, message?: Message): TaskRun | undefined {
  if (run && message && run.outputMessageId === message.id && run.groupId === message.groupId &&
      run.status !== "failed" && resultState(message, run).failed) {
    return { ...run, status: "failed" };
  }
  return run;
}
