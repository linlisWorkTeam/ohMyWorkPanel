import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Goal, Group, ProjectVersion, VersionBoard } from "../types";
import { GoalDetail } from "./GoalDetail";
import { GoalsPage } from "./GoalsPage";
import { acceptanceReady, goalVersions, occupiesSlot, selectedGoal } from "./goalState";

const group: Group = {
  id: "g", groupKind: "project", name: "项目", workspacePath: "/project", ownerMemberId: "manager",
  adminMemberId: "bot", createdAt: 1,
};
const goal: Goal = {
  id: "objective", groupId: "g", objective: "发布面板", status: "draft", createdAt: 1, startedAt: null,
  rounds: [], autoAdvance: false, requireApprovalEachRound: false, stopReason: null,
  budget: { maxRounds: 0, maxWallTimeMs: 0, maxTokens: 0, maxNoProgressRounds: 0, maxConsecutiveFailures: 0 },
};
const ready: Goal = {
  ...goal, status: "awaiting_acceptance", requireApprovalEachRound: true,
  rounds: [{ index: 0, verdict: "goal_met", finishedAt: 2, summary: "达成", evidence: ["<b>正确</b>"], tokensUsed: 5 }],
  acceptance: { roundIndex: 0, decisionId: "private-id", evidence: ["<b>正确</b>"] },
};
const view = (current: Goal, canManage: boolean, groupFields?: Partial<Group>) =>
  renderToStaticMarkup(<GoalsPage group={{ ...group, ...groupFields }} canManage={canManage}
    feed={{ items: [current], loaded: true, refresh: async () => {} }} />);

describe("goal lifecycle", () => {
  it("separates read access, project management and historical termination", () => {
    const reader = view(ready, false);
    expect(reader).toContain("&lt;b&gt;正确&lt;/b&gt;");
    expect(reader).not.toMatch(/新建目标|终止目标|通过终验|批准本轮|退回|private-id/);
    for (const context of [{ groupKind: "chat" }, { isSystem: true }]) {
      const history = view(ready, true, context);
      expect(history).toContain("终止目标");
      expect(history).not.toMatch(/新建目标|启动目标|通过终验|退回|批准本轮/);
      expect(view({ ...goal, status: "paused" }, true, context)).not.toContain("恢复目标");
    }
    expect(view(goal, true)).toContain("新建目标");
    expect(view(goal, true)).toContain("启动目标");
  });

  it("preserves evidence but prevents even termination in archived groups with stale management privileges", () => {
    for (const groupKind of ["chat", "project"]) {
      const history = view(ready, true, { archived: true, groupKind });
      expect(history).toContain("&lt;b&gt;正确&lt;/b&gt;");
      expect(history).not.toMatch(/可终止|终止目标|新建目标|通过终验|批准本轮|退回|解除绑定/);
      expect(history).toContain("本群已归档，仅可查看目标历史。");
    }
  });

  it("requires a decision tied to the latest round and non-empty evidence, independently of round approval", () => {
    expect(acceptanceReady(ready)).toBe(true);
    expect(acceptanceReady({ ...ready, rounds: [{ ...ready.rounds[0], evidence: [] }] })).toBe(false);
    expect(view(ready, true)).toContain("通过终验");
    expect(view(ready, true)).not.toContain("批准本轮");
    const progress = view({ ...ready, status: "awaiting_approval" }, true);
    expect(progress).toContain("批准本轮");
    expect(progress).not.toContain("通过终验");
    for (const patch of [{ roundIndex: 1 }, { decisionId: "" }, { evidence: [] },
      { evidence: ["  "] }, { evidence: Array(9).fill("x") }, { evidence: ["伪造的另一轮"] }]) {
      const malformed = { ...ready, acceptance: { ...ready.acceptance!, ...patch } };
      expect(acceptanceReady(malformed)).toBe(false);
      expect(view(malformed, true)).not.toContain("通过终验");
    }
  });

  it("shows public plan history without commands, internal ids or active HTML", () => {
    const sample = {
      roundIndex: 0, priority: "normal" as const, plan: "<img>重新测试", action: "assign" as const,
      memberId: "private-id", status: "failed" as const, summary: "<b>重试失败</b>",
      instruction: "private-input", runId: "private-run",
    };
    const html = view({ ...goal, status: "paused", work: { plan: sample.plan, priority: "normal", history: [
      sample, { ...sample, status: "cancelled", action: "retry", summary: null },
    ] } }, false);
    expect(html).toContain("管理员计划");
    expect(html).toContain("普通优先级");
    expect(html).toContain("已移除成员");
    expect(html).toContain("&lt;img&gt;重新测试");
    expect(html).toContain("&lt;b&gt;重试失败&lt;/b&gt;");
    expect(html).toContain("已取消");
    expect(html).not.toMatch(/private-|<img>|<b>|通过终验/);
    expect(view(goal, true)).not.toContain("计划与委派记录");
  });

  it("distinguishes a proposed delegation from approved manual or automatic dispatch", () => {
    const proposed: Goal = {
      ...goal, status: "active", requireApprovalEachRound: true,
      work: { plan: "执行测试", priority: "normal", history: [{
        roundIndex: 1, plan: "执行测试", priority: "normal", action: "reassign",
        memberId: "next", status: "planned",
      }] },
    };
    expect(view(proposed, false)).not.toContain("点击“推进一轮”");
    expect(view(proposed, true)).toContain("点击“推进一轮”");
    expect(view({ ...proposed, autoAdvance: true }, true)).toContain("等待自动派发");
    expect(view({ ...proposed, status: "awaiting_approval" }, true)).toContain("批准本轮后");
    expect(view({ ...proposed, status: "paused" }, true)).not.toContain("派发任务");
  });

  it("separates a proposal from acceptance and restricts decisions by role and origin", () => {
    const proposal = { action: "revise" as const, objective: "<img>仅测试", plan: "调整计划",
      constraints: "不发起请求", decisionId: "hidden-proposal-id", canApply: true };
    const brief = { plan: "原计划", criteria: "离线通过", constraints: "", history: [], proposal };
    const changed = { ...ready, brief };
    expect(selectedGoal([{ ...goal, status: "active" }, changed])).toBe(changed);
    const owner = view(changed, true);
    expect(owner).toContain("待确认的调整");
    expect(owner).toContain("采纳调整");
    expect(owner).toContain("拒绝调整");
    expect(owner).toContain("&lt;img&gt;仅测试");
    expect(owner).toContain("旧终验");
    for (const action of ["pause", "revise"] as const) {
      const pending = view({ ...changed, status: "awaiting_approval", autoAdvance: true,
        brief: { ...brief, proposal: { ...proposal, action } } }, true);
      expect(pending).toContain("仍需单独批准本轮");
      expect(pending).toContain("批准本轮后");
      expect(pending).not.toContain("恢复目标后");
    }
    expect(owner).not.toMatch(/hidden-proposal-id|<img>/);
    expect(view(changed, false)).not.toMatch(/采纳调整|拒绝调整/);
    const other = view({ ...changed, brief: { ...brief, proposal: { ...proposal, canApply: false } } }, true);
    expect(other).toContain("拒绝调整");
    expect(other).not.toContain("采纳调整");
    expect(view({ ...changed, status: "completed" }, true)).not.toContain("待确认的调整");
    expect(view(changed, true, { groupKind: "chat" })).not.toContain("待确认的调整");
    const resume = view({ ...changed, status: "paused", autoAdvance: true,
      brief: { ...brief, proposal: { ...proposal, action: "resume" } } }, true);
    expect(resume).toContain("继续产生费用");
  });

  it("protects the active slot while a goal is running, awaiting approval or awaiting acceptance", () => {
    for (const status of ["active", "awaiting_approval", "awaiting_acceptance"] as const) {
      const active = { ...goal, id: "active", status };
      expect(selectedGoal([goal, active])).toBe(active);
      expect(occupiesSlot(active)).toBe(true);
    }
    for (const status of ["paused", "draft", "completed", "aborted"] as const) {
      expect(occupiesSlot({ ...goal, status })).toBe(false);
    }
    const disabled = renderToStaticMarkup(
      <GoalDetail goal={goal} canManage project occupied busy={false} act={async () => {}} />,
    );
    expect(disabled).toMatch(/disabled=""[^>]*>启动目标/);
  });

  it("offers only the group's unambiguous current version, preserves old association without dispatch", () => {
    const version = { id: "version", groupId: group.id, name: "delivery", status: "planning" } as ProjectVersion;
    const board = { activeVersionId: version.id, versions: [version] } as VersionBoard;
    expect(goalVersions(board, group.id).current).toEqual(version);
    expect(goalVersions(board, "another").current).toBeUndefined();
    expect(goalVersions({ ...board, conflictVersionIds: ["a", "b"] }, group.id).current).toBeUndefined();
    const archived = goalVersions({ ...board, versions: [{ ...version, status: "released" }] }, group.id);
    expect(archived.current).toBeUndefined();
    const stale = renderToStaticMarkup(<GoalDetail goal={{ ...goal, versionId: version.id, status: "paused" }}
      canManage project occupied={false} busy={false} versions={archived} act={async () => {}} />);
    expect(stale).toContain("绑定版本 · delivery");
    expect(stale).toMatch(/disabled=""[^>]*>恢复目标/);
  });
});

describe("Web goal decisions", () => {
  afterEach(() => vi.unstubAllGlobals());
  it("binds a change to the selected goal and ticket, separately from acceptance", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const request = vi.fn(async () => Response.json(ready));
    vi.stubGlobal("fetch", request);
    const { api } = await import("../api-web");
    const input = { goalId: "g/1", decisionId: "ticket", decision: "reject" } as const;
    await api.decideGoalChange(input);
    expect(request).toHaveBeenCalledWith("/api/goals/g%2F1/change",
      expect.objectContaining({ method: "POST", body: JSON.stringify(input) }));
  });
  it("sends the bound receipt via a separate endpoint", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const request = vi.fn(async () => Response.json(ready));
    vi.stubGlobal("fetch", request);
    const { api } = await import("../api-web");
    const input = { goalId: "g/1", decisionId: "ticket", decision: "return" } as const;
    await api.decideGoalAcceptance(input);
    expect(request).toHaveBeenCalledWith("/api/goals/g%2F1/acceptance",
      expect.objectContaining({ method: "POST", body: JSON.stringify(input) }));
  });
});
