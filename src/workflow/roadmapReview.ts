import type { Clarification, RoadmapText } from "../types";

type Proposal = NonNullable<Clarification["draft"]>;
type Fields = RoadmapText & { name: string };
type ReviewChoice = "load" | "keep";

export interface RoadmapEdit {
  original: Fields;
  fields: Fields;
  review?: { choice: ReviewChoice; runId: string; before: Fields };
}

export function fieldsFrom({ name, what, who, how, oneLiner }: Fields): Fields {
  return { name, what, who, how, oneLiner };
}

export function chooseDraft(edit: RoadmapEdit, draft: Proposal, choice: ReviewChoice): RoadmapEdit {
  const { what, who, how, oneLiner, runId } = draft;
  const before = edit.review?.runId === runId && edit.review.choice === "load" ? edit.review.before : edit.fields;
  const fields = choice === "load"
    ? { name: edit.fields.name, what, who, how, oneLiner }
    : { ...before, name: edit.fields.name };
  return { ...edit, fields, review: { choice, runId, before } };
}

export function reviewState(saved: Fields, edit: RoadmapEdit, draft?: Proposal | null) {
  const keys = Object.keys(edit.original) as (keyof Fields)[];
  if (keys.some(key => saved[key] !== edit.original[key])) return "changed";
  if (draft) return draft.runId === edit.review?.runId ? "reviewed" : "pending";
  return edit.review ? "withdrawn" : "none";
}
