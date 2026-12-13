import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { GroupState, TaskRun } from "../types";
import { SceneFlow } from "./SceneFlow";

const run = (id: string, agentMemberId: string, fields: Partial<TaskRun> = {}) => ({
  id, groupId: "g", rootMessageId: "request", agentMemberId, status: "completed",
  outputMessageId: "output-" + id, parentRunId: null, depth: 0, ...fields,
});
function snapshot() {
  return {
    group: { id: "g" },
    members: ["user", "Admin", "Builder", "Bot"].map(id => ({
      id, displayName: id, groupId: "g", kind: id === "user" ? "user" : id === "Bot" ? "chatbot" : "agent",
    })),
    runs: [
      run("parent", "Admin"),
      run("review", "Builder", { depth: 1, parentRunId: "parent", rootMessageId: "output-parent" }),
      run("child", "Bot", { depth: 1, parentRunId: "parent", rootMessageId: "output-parent" }),
      run("work", "Builder", { status: "running", phase: "streaming" }),
    ],
    messages: [
      { id: "request", groupId: "g", senderMemberId: "user", status: "completed", content: "check the build" },
      { id: "output-parent", groupId: "g", senderMemberId: "Admin", status: "completed", content: "!delegate @Builder" },
      { id: "other", groupId: "x", senderMemberId: "Admin", status: "completed", content: "not local" },
    ],
    delegations: [{ runId: "child", fromMemberId: "Admin", kind: "task" }],
    handoffs: [{ sourceMessageId: "output-parent", sourceMemberId: "Admin", targetMemberId: "Bot", status: "declined" }],
    collaborations: [{
      id: "exchange", messageId: "request", peerName: "Team B", scope: "tasks", question: "What changed?",
      status: "pending", direction: "incoming", summary: "private answer",
    }],
  } as GroupState;
}
const render = (state: GroupState) => renderToStaticMarkup(<SceneFlow state={state} />);

describe("scene collaboration", () => {
  it("draws only dispatch-backed arrows and reuses the public handoff and agreement cards", () => {
    const state = snapshot();
    const html = render(state);
    expect(html).toContain("Builder · 流式输出");
    expect(html).toContain("check the build");
    expect(html).toContain("委派 1");
    expect(html).toContain("Admin → Bot");
    expect(html).toContain("发送方判断无需交接");
    expect(html).toContain("等待授权");
    expect(html).not.toMatch(/private answer|!delegate/);
    state.collaborations![0].status = "accepted";
    expect(render(state)).toContain("private answer");
  });

  it("discards wrong groups, broken edges and ambiguous cards", () => {
    const state = snapshot();
    state.runs[0].groupId = "x";
    state.handoffs![0].sourceMessageId = "other";
    state.collaborations!.push({ ...state.collaborations![0] });
    expect(render(state)).not.toMatch(/协作关系|private answer|Team B/);
  });

  it("keeps goal, cross-group and manager instructions out of task previews", () => {
    const state = snapshot();
    state.queue = { pending: [], waiting: [], goalRunIds: ["work"] };
    state.delegations!.push({ runId: "work", kind: "goal", fromMemberId: "Admin" });
    expect(render(state)).toContain("目标委派");
    expect(render(state)).not.toContain("check the build");
    state.queue.goalRunIds = [];
    state.isolatedCollaborationRunIds = ["work"];
    expect(render(state)).not.toContain("check the build");
    state.isolatedCollaborationRunIds = [];
    state.delegations = [];
    state.reworks = { work: { decision: true, round: 1, originalRunId: "child", feedback: "", requesterMemberId: "user" } };
    expect(render(state)).not.toContain("check the build");
  });
});
