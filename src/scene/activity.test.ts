import { describe, expect, it } from "vitest";
import type { QueueItem, TaskRun } from "../types";
import { sceneActivity } from "./activity";

const actor = {
  id: "c", groupId: "g", displayName: "Codex", kind: "agent", isActive: true,
  roleDescription: "开发", adapter: "codex",
} as const;
const run = (status: TaskRun["status"], index: number) => ({
  id: String(index), groupId: "g", agentMemberId: "c", status, createdAt: index,
});
const item: QueueItem = {
  runId: "2", agentMemberId: "c", requesterMemberId: "u", instruction: "work", error: null, priority: false,
};

describe("scene activity", () => {
  it("keeps only active workers in the selected group", () => {
    const agents = sceneActivity("g", [
      actor, { ...actor, id: "bot", kind: "chatbot" }, { ...actor, id: "u", kind: "user" },
      { ...actor, id: "hidden", isActive: false }, { ...actor, id: "other", groupId: "else" },
    ], [{ ...run("running", 2), groupId: "else" }]);
    expect(agents.map(a => [a.id, a.state])).toEqual([["c", "idle"], ["bot", "idle"]]);
  });

  it("keeps the actual running phase over queued and pending work, without mutating the feed", () => {
    const runs = [{ ...run("running", 4), phase: "awaiting_first_token" }, run("failed", 2), run("queued", 5)];
    const queue = { pending: [item], waiting: [{ ...item, runId: "5" }] };
    expect(sceneActivity("g", [actor], runs, queue)[0].state).toBe("thinking");
    expect(runs.map(r => r.id)).toEqual(["4", "2", "5"]);
    expect(sceneActivity("g", [actor], [run("completed", 4)], queue)[0].state).toBe("blocked");
  });

  it("keeps a paused task visible across a restart even outside the loaded window", () => {
    const waiting = [{ ...item, runId: "5" }];
    const paused = { pending: [{ ...item, resumable: true }], waiting };
    expect(sceneActivity("g", [actor], [], paused)[0].state).toBe("paused");
    expect(sceneActivity("g", [actor], [], { pending: [], waiting })[0].state).toBe("queued");
    expect(sceneActivity("g", [actor], [run("completed", 3), run("interrupted", 2)])[0].state).toBe("done");
    expect(sceneActivity("g", [actor], [run("queued", 3), run("completed", 4)])[0].state).toBe("queued");
  });
});
