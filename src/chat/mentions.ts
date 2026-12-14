import { blockedRuntime, availableMember } from "../members/memberForm";
import type { Group, Member } from "../types";

export function findMentions(content: string, members: Pick<Member, "id" | "displayName" | "isActive">[]) {
  if (!content.includes("@")) return [];
  const byName = new Map<string, string>();
  for (const { displayName, isActive, id } of members) {
    if (isActive && displayName.trim() && !byName.has(displayName)) byName.set(displayName, id);
  }
  if (!byName.size) return [];
  // Prefer the longest name at one @, while scanning the text left to right.
  const names = [...byName.keys()]
    .sort((a, b) => b.length - a.length)
    .map((name) => name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  const boundary = "[\\s，、。,.!?！？:：;；()（）]";
  const pattern = new RegExp(`(?:^|${boundary})@(${names.join("|")})(?=$|${boundary})`, "gu");
  return Array.from(content.matchAll(pattern), (match) => {
    const end = match.index + match[0].length;
    return { id: byName.get(match[1])!, start: end - match[1].length - 1, end };
  });
}

export function findMentionedMemberIds(content: string, members: Member[]): string[] {
  return [...new Set(findMentions(content, members.filter(availableMember)).map(({ id }) => id))];
}

export function currentMentionQuery(content: string): string | null {
  const match = content.match(/@([^\s@]*)$/u);
  return match ? match[1] : null;
}

// Dropping an explicit @ would silently send the request to the default responder.
export function checkWorkerMentions(content: string, ids: string[], members: Member[], group?: Group, guideChat = false) {
  if (group?.groupKind === "project" && /^\s*\/\s*(?:board|approve|wave)(?:\s|$)/.test(content)) return;
  const blocked = members.filter(member => member.kind !== "user" && !availableMember(member));
  const targets = new Set(ids);
  if (content.includes("@")) {
    const roster = [...members.filter(availableMember), ...blocked.map(member => ({ ...member, isActive: true }))];
    for (const mention of findMentions(content, roster)) targets.add(mention.id);
  }
  if (!targets.size && group) {
    if (group.adminMemberId) targets.add(group.adminMemberId);
    else if (guideChat && group.isSystem) {
      const bot = members.filter(m => m.kind === "chatbot" && m.isActive)
        .sort((a, b) => a.createdAt - b.createdAt || a.id.localeCompare(b.id))[0];
      if (bot) targets.add(bot.id);
    }
  }
  for (const member of members) {
    if (!targets.has(member.id) || !availableMember(member)) continue;
    const blocked = blockedRuntime(member);
    if (blocked) throw new Error(blocked.notice);
  }
  if (blocked.some(member => targets.has(member.id))) {
    throw new Error("提及的成员待移除或已停用，请改选其他成员。");
  }
}
