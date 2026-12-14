import { availableMember } from "../members/memberForm";
import type { Member } from "../types";
import { findMentions } from "./mentions";

type Target = Pick<Member, "id" | "displayName">;
export type Draft = { text: string; targets: Target[] };

// Keep the original identity while its mention remains in the edited text.
// Old names come first so a replacement with the same name cannot take over.
export function pinDraft(text: string, members: Member[], prior?: Draft): Draft {
  if (!text.includes("@")) return { text, targets: [] };
  const pinned = prior?.targets.map(t => ({ ...t, isActive: true })) ?? [];
  const matches = findMentions(text, [...pinned, ...members.filter(availableMember)]);
  const targets = matches.map(({ id, start, end }) => ({ id, displayName: text.slice(start + 1, end) }));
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
