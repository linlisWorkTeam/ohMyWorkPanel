import { availableMember } from "../members/memberForm";
import type { Member } from "../types";

export function findMentions(content: string, members: Member[]) {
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
export function checkWorkerMentions(content: string, ids: string[], members: Member[]) {
  const blocked = members.filter(member => member.kind !== "user" && !availableMember(member));
  if (!blocked.length) return;
  const targets = new Set(ids);
  if (content.includes("@")) {
    const roster = [...members.filter(availableMember), ...blocked.map(member => ({ ...member, isActive: true }))];
    for (const mention of findMentions(content, roster)) targets.add(mention.id);
  }
  if (blocked.some(member => targets.has(member.id))) {
    throw new Error("提及的成员待移除或已停用，请改选其他成员。");
  }
}
