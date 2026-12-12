import { describe, expect, it } from "vitest";
import { chooseDraft, fieldsFrom, reviewState, type RoadmapEdit } from "./roadmapReview";

describe("roadmap draft review", () => {
  const original = { name: "v1", what: "saved", who: "owner", how: "steps", oneLiner: "summary" };
  const draft = { ...original, name: "must not rename", runId: "r1", what: "suggested" };
  const edit: RoadmapEdit = { original, fields: { ...original, what: "my local edit" } };

  it("loads just the proposal fields and can restore local edits without mutating the saved version", () => {
    const loaded = chooseDraft(edit, draft, "load");
    expect(loaded.fields).toEqual({ ...original, what: "suggested" });
    expect(chooseDraft(loaded, draft, "keep").fields).toEqual(edit.fields);
    expect(fieldsFrom(original).what).toBe("saved");
    expect(reviewState(original, loaded, draft)).toBe("reviewed");
  });

  it("requires another explicit choice if proposals are replaced, withdrawn or the saved version changes", () => {
    const kept = chooseDraft(edit, draft, "keep");
    expect(reviewState(original, edit, draft)).toBe("pending");
    expect(reviewState(original, kept, draft)).toBe("reviewed");
    expect(reviewState(original, kept, { ...draft, runId: "r2" })).toBe("pending");
    expect(reviewState(original, kept, null)).toBe("withdrawn");
    expect(reviewState({ ...original, what: "someone else" }, kept, draft)).toBe("changed");
  });
});
