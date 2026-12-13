import { describe, expect, it } from "vitest";
import type { GroupState, QueueItem, TaskRun } from "../types";
import { canDecide, mayManageQueue, moveWaiting, runRoute, waitingPriority } from "./queueAccess";

const row = (runId: string, priority = false): QueueItem => ({
  runId, requesterMemberId: "alice", agentMemberId: "bot", instruction: runId, priority, error: null,
});

describe("queue operations", () => {
  it("reserves whole-queue actions for the platform admin or group owner", () => {
    expect(mayManageQueue("owner", "owner", false)).toBe(true);
    expect(mayManageQueue("owner", "other", true)).toBe(true);
    expect(mayManageQueue("owner", null, false)).toBe(false);
    expect(mayManageQueue("owner", "alice", false)).toBe(false);
    expect(canDecide(row("self"), "alice", false)).toBe(true);
    expect(canDecide(row("other"), "bob", false)).toBe(false);
  });

  it("sends a complete order and never moves an item across priority classes", () => {
    const waiting = [row("a", true), row("b", true), row("c"), row("d"), row("e")];
    expect(moveWaiting(waiting, "a", "b")).toEqual(["b", "a", "c", "d", "e"]);
    expect(moveWaiting(waiting, "e", "c")).toEqual(["a", "b", "e", "c", "d"]);
    expect(moveWaiting(waiting, "b", "c")).toBeNull();
    expect(moveWaiting(waiting, "gone", "d")).toBeNull();
    expect(waiting.map(item => item.runId)).toEqual(["a", "b", "c", "d", "e"]);
  });

  it("keeps manual jumps ahead of automatic decisions and rework", () => {
    const waiting = [row("jump", true), { ...row("decide"), reviewDecision: true },
      { ...row("redo"), reviewRework: true }, row("regular")];
    expect(moveWaiting(waiting, "jump", "decide")).toBeNull();
    expect(moveWaiting(waiting, "redo", "regular")).toBeNull();
    expect(moveWaiting(waiting, "decide", "redo")).toEqual(["jump", "redo", "decide", "regular"]);
  });

  it("keeps automatic collaboration tiers separate while allowing equal-tier moves", () => {
    const waiting: QueueItem[] = [row("jump", true), { ...row("redo"), reviewRework: true },
      ...(["resume", "high", "normal", "low"] as const).map(value => ({ ...row(value), collaborationPriority: value }))];
    for (const [i, item] of waiting.slice(1).entries()) {
      expect(moveWaiting(waiting, item.runId, waiting[i].runId)).toBeNull();
    }
    expect(moveWaiting([...waiting, row("ordinary")], "ordinary", "normal")).toBeTruthy();
  });

  it("orders Goal steps relative to ordinary work, below jumps, decisions and resumed collaboration", () => {
    const waiting: QueueItem[] = [
      row("jump", true), { ...row("review"), reviewDecision: true }, { ...row("resume"), collaborationPriority: "resume" },
      { ...row("next"), goalPriority: "high" }, { ...row("urgent"), collaborationPriority: "high" },
      row("ordinary"), { ...row("normal"), goalPriority: "normal" }, { ...row("later"), goalPriority: "low" },
    ];
    expect(waiting.map(waitingPriority)).toEqual([5, 4, 3, 2, 2, 1, 1, 0]);
    expect(moveWaiting(waiting, "next", "ordinary")).toBeNull();
    expect(moveWaiting(waiting, "next", "urgent")).toBeTruthy();
    expect(moveWaiting(waiting, "later", "normal")).toBeNull();
  });

  it("only offers personal chat controls for a direct, active human request", () => {
    const run = { id: "r", groupId: "g", rootMessageId: "m", parentRunId: null, depth: 0, status: "running" } as TaskRun;
    const state: GroupState = {
      group: { id: "g", groupKind: "chat", name: "chat", workspacePath: "", ownerMemberId: "owner", adminMemberId: null, createdAt: 1 },
      members: [{ id: "alice", groupId: "g", kind: "user", isActive: true } as GroupState["members"][number]],
      messages: [{ id: "m", senderMemberId: "alice", groupId: "g", content: "hello", parentRunId: null, status: "completed", createdAt: 1 }],
      runs: [run],
    };
    const interrupted = { ...run, status: "interrupted" } as TaskRun;
    const afterRestart = { ...state, runs: [interrupted], queue: { pending: [], waiting: [] } };
    expect(runRoute(afterRestart, interrupted, "alice", false)).toBe("legacy");
    expect(runRoute(afterRestart, interrupted, "bob", false)).toBeNull();
    expect(runRoute(afterRestart, interrupted, "owner", true)).toBe("legacy");
    expect(runRoute({ ...afterRestart, group: { ...state.group, groupKind: "project" } },
      interrupted, "owner", true)).toBeNull();
    const route = () => runRoute(state, run, "alice", false);
    expect(route()).toBe("legacy");
    expect(runRoute(state, run, "bob", false)).toBeNull();
    state.members[0].isActive = false;
    expect(route()).toBeNull();
    state.members[0].isActive = true;
    state.messages[0].groupId = "other";
    expect(route()).toBeNull();
    state.messages[0].groupId = "g";
    run.parentRunId = "parent";
    expect(route()).toBeNull();
    expect(runRoute(state, run, "owner", true)).toBe("legacy");
  });

  it("routes legacy controls through the same ownership and current-state checks", () => {
    const run = { id: "r", groupId: "g", rootMessageId: "m", status: "failed" } as TaskRun;
    const state: GroupState = {
      group: { id: "g", groupKind: "project", name: "team", workspacePath: "/workspace", ownerMemberId: "owner", adminMemberId: "bot", createdAt: 1 },
      members: [{ id: "alice", kind: "user" } as GroupState["members"][number]], runs: [run],
      messages: [{ id: "m", senderMemberId: "alice", groupId: "g", content: "hello", parentRunId: null, status: "completed", createdAt: 1 }],
      queue: { pending: [row("r")], waiting: [] },
    };
    expect(runRoute(state, run, "bob", false)).toBeNull();
    expect(runRoute(state, run, "bob", true)).toBe("queue");
    expect(runRoute(state, run, "alice", false)).toBe("queue");
    state.queue!.goalRunIds = ["r"];
    expect(runRoute(state, run, "owner", true)).toBeNull();
    run.status = "awaiting_review";
    state.queue!.pending = [];
    expect(runRoute(state, run, "owner", true)).toBe("legacy");
    run.status = "failed";
    delete state.queue!.goalRunIds;
    state.isolatedCollaborationRunIds = ["r"];
    expect(runRoute(state, run, "owner", true)).toBeNull();
    run.status = "queued";
    state.queue!.waiting = [row("r")];
    expect(runRoute(state, run, "alice", false)).toBe("queue");
    run.status = "failed";
    delete state.isolatedCollaborationRunIds;
    state.queue!.pending = [{ ...row("r"), conflictKeywords: ["发布"] }];
    expect(runRoute(state, run, "alice", false)).toBeNull();
    expect(runRoute(state, run, "owner", true)).toBeNull();
    run.status = "queued";
    expect(runRoute(state, run, "owner", true)).toBeNull();
    run.status = "failed";
    state.queue!.pending = [];
    expect(runRoute(state, run, "alice", false)).toBeNull();
    run.status = "cancelled";
    expect(runRoute(state, run, "alice", false)).toBeNull();
    run.status = "running";
    expect(runRoute(state, run, "alice", false)).toBe("legacy");
    expect(runRoute(state, run, "bob", false)).toBeNull();
    state.queue!.running = { runId: "r", requesterMemberId: "bob", agentMemberId: "bot", warningId: null, appended: [] };
    expect(runRoute(state, run, "alice", false)).toBeNull();
    expect(runRoute(state, run, "bob", false)).toBe("legacy");
    expect(runRoute(state, { ...run, groupId: "another" }, "alice", true)).toBeNull();
    expect(runRoute(state, { ...run, status: "queued" }, "alice", true)).toBeNull();
    state.isolatedCollaborationRunIds = ["r"];
    run.status = "awaiting_review";
    run.reviewStatus = "pending";
    state.reworks = { r: { requesterMemberId: "bob", originalRunId: "original", round: 3, feedback: "修复" } };
    expect(runRoute(state, run, "alice", false)).toBeNull();
    state.messages = [];
    expect(runRoute(state, run, "bob", false)).toBe("legacy");
    expect(runRoute(state, run, "owner", true)).toBe("legacy");
    run.status = "changes_requested";
    expect(runRoute(state, run, "owner", true)).toBeNull();
  });
});
