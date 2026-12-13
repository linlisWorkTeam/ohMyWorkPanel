import { describe, expect, it } from "vitest";
import type { GroupState, Member } from "../types";
import { actorsIn, canSendTo, resumableTasks, sceneRequest } from "./desk";

const actor = (id: string, groupId = "here"): Member => ({
  id, displayName: id, kind: "agent", isActive: true, groupId, adapter: "codex",
} as Member);
const first = actor("First");
const other = actor("Other");
const disabled = { ...actor("Disabled"), runtimeStatus: "missing" } as Member;
const foreign = actor("Foreign", "elsewhere");
function group() {
  return {
    group: { id: "here" },
    members: [first, other, disabled, foreign],
    queue: {
      waiting: [],
      pending: [
        { agentMemberId: first.id, runId: "mine", requesterMemberId: "me", resumable: true },
        { agentMemberId: first.id, runId: "peer", requesterMemberId: "peer", resumable: true },
        { agentMemberId: first.id, runId: "conflict", requesterMemberId: "me", resumable: true, conflictKeywords: ["deny"] },
        { agentMemberId: other.id, runId: "other", requesterMemberId: "me", resumable: true },
        { agentMemberId: first.id, runId: "failed", requesterMemberId: "me" },
      ],
    },
  } as unknown as GroupState;
}

describe("scene task desk", () => {
  it("sends exactly one selected target without merging a chat quote or other mentions", () => {
    const state = group();
    expect(sceneRequest(state, first, " Test ", "me")).toEqual({ recipient: first.id, request: "Test" });
    expect(() => sceneRequest(state, first, "@Other split", "me")).toThrow("多人协作");
    expect(() => sceneRequest(state, first, "task", null)).toThrow();
    expect(() => sceneRequest(state, first, " ", "me")).toThrow();
    expect(actorsIn(state)).not.toContain(foreign);
    for (const member of [disabled, foreign, { ...first, groupId: "gone" }]) {
      expect(() => sceneRequest(state, member, "task", "me")).toThrow();
    }
    state.members = [other];
    expect(canSendTo(state, first.id, "me")).toBe(false);
  });
  it("limits resume to the authorized seat and decision", () => {
    const state = group();
    const ids = (manager: boolean) => resumableTasks(state, first, "me", manager).map(item => item.runId);
    expect(ids(false)).toEqual(["mine"]);
    expect(ids(true)).toEqual(["mine", "peer"]);
    state.group.archived = true;
    expect(ids(true)).toEqual([]);
    expect(() => sceneRequest(state, first, "task", "me")).toThrow();
  });
});
