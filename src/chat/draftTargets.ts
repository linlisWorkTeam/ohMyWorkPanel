import { availableMember } from "../members/memberForm";
import type { Member } from "../types";
import { findMentions } from "./mentions";

type Target = Pick<Member, "id" | "displayName">;
export type Draft = { text: string; targets: Target[] };

// Map intact mention spans across the edit. A new, longer name may cover
// existing prose. Completing that name by typing is a different operation.
function preservedMentions(prior: Draft, text: string, names: (Target & { isActive: boolean })[]) {
  const before = prior.text;
  const limit = Math.min(text.length, before.length);
  let prefix = 0;
  while (prefix < limit && text[prefix] === before[prefix]) prefix++;
  let suffix = 0;
  while (suffix < limit && text[text.length - 1 - suffix] === before[before.length - 1 - suffix]) suffix++;

  const previous = new Map<number, Target>();
  findMentions(before, names).forEach(({ start }, i) => {
    const target = prior.targets[i];
    if (target && before.startsWith("@" + target.displayName, start)) previous.set(start, target);
  });
  return (start: number, end: number) => {
    if (end <= prefix) return previous.get(start);
    if (start >= text.length - suffix) return previous.get(start + before.length - text.length);
  };
}

// Keep the original identity while its mention remains in the edited text.
// Old names come first so a replacement with the same name cannot take over.
export function pinDraft(text: string, members: Member[], prior?: Draft): Draft {
  if (!text.includes("@")) return { text, targets: [] };
  const pinned = prior?.targets.map(t => ({ ...t, isActive: true })) ?? [];
  const matches = findMentions(text, [...pinned, ...members.filter(availableMember)]);
  const preserved = prior?.targets.length ? preservedMentions(prior, text, pinned) : undefined;
  const targets = matches.map(({ id, start, end }) => {
    const previous = preserved?.(start, end);
    const displayName = text.slice(start + 1, end);
    return previous && previous.displayName.length < displayName.length ? previous : { id, displayName };
  });
  return { text, targets };
}

export function assertDraftTargets(draft: Draft, members: Member[]) {
  const current = pinDraft(draft.text, members).targets;
  if (current.length !== draft.targets.length || current.some(({ id, displayName }, i) =>
    id !== draft.targets[i].id || displayName !== draft.targets[i].displayName)) {
    throw new Error("提及的成员已变更，请删除原提及并重新选择。");
  }
}

// Legacy drafts are plain text, including pasted JSON. Keep one key so the
// existing departure and deletion paths also clear the saved recipients.
const PREFIX = "\u0000draft1:";

export function encodeDraft(draft: Draft) {
  return draft.text ? PREFIX + JSON.stringify(draft) : "";
}

export function decodeDraft(raw: string): Draft {
  const empty = { text: "", targets: [] };
  if (!raw.startsWith(PREFIX)) return { text: raw, targets: [] };
  try {
    const value = JSON.parse(raw.slice(PREFIX.length));
    if (typeof value?.text !== "string" || !Array.isArray(value.targets)) return empty;
    const targets: Target[] = [];
    for (const target of value.targets) {
      if (typeof target?.id !== "string" || !target.id.trim() ||
          typeof target.displayName !== "string" || !target.displayName.trim()) return empty;
      targets.push({ id: target.id, displayName: target.displayName });
    }
    return { text: value.text, targets };
  } catch {
    return empty;
  }
}
