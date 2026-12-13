import { describe, expect, it } from "vitest";
import type { Member } from "../types";
import { assertDraftTargets, decodeDraft, encodeDraft, pinDraft } from "./draftTargets";

function worker(id: string, displayName = "Claude Code") {
  return { id, displayName, kind: "agent", adapter: "claude-code", isActive: true } as Member;
}

describe("explicit draft targets", () => {
  const original = worker("old");
  const other = worker("review", "Reviewer");
  const replacement = worker("new");
  const draft = pinDraft("@Claude Code @Reviewer task", [other, original]);

  it("never silently reroutes to a replacement, shorter name, or administrator", () => {
    for (const roster of [[replacement, other], [worker("other", "Claude"), other], [other], []]) {
      expect(() => assertDraftTargets(draft, roster)).toThrow(/请删除原提及/);
      const edited = pinDraft(draft.text + " more", roster, draft);
      expect(() => assertDraftTargets(edited, roster)).toThrow();
    }
    const cleared = pinDraft("@Reviewer new", [replacement, other], draft);
    expect(cleared.targets.map(t => t.id)).toEqual(["review"]);
    const selected = pinDraft(draft.text, [replacement, other], cleared);
    expect(selected.targets.map(t => t.id)).toEqual(["new", "review"]);
    expect(() => assertDraftTargets(selected, [other, replacement])).not.toThrow();
  });

  it("resolves a longer display name as the user finishes typing", () => {
    const roster = [worker("short", "Claude"), original];
    const initial = pinDraft("@Claude ", roster);
    const completed = pinDraft("@Claude Code do this", roster, initial);
    expect(completed.targets).toEqual([{ id: "old", displayName: "Claude Code" }]);
    expect(() => assertDraftTargets(completed, roster)).not.toThrow();
  });

  it("preserves identity without interpreting legacy JSON as metadata or sending damaged storage", () => {
    expect(decodeDraft(encodeDraft(draft))).toEqual(draft);
    expect(encodeDraft({ ...draft, text: "" })).toBe("");
    const json = JSON.stringify(draft);
    expect(decodeDraft(json)).toEqual({ text: json, targets: [] });
    for (const raw of ["{", "null", '{"text":"test","targets":[{"id":" ","displayName":"Dev"}]}']) {
      expect(decodeDraft("\0draft1:" + raw)).toEqual({ text: "", targets: [] });
    }
  });
});
