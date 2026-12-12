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
  return [...new Set(findMentions(content, members).map(({ id }) => id))];
}

export function currentMentionQuery(content: string): string | null {
  const match = content.match(/@([^\s@]*)$/u);
  return match ? match[1] : null;
}
