import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AgentGitItem, CollaborationCard, QueueItem } from "../types";
import { QueueBoard } from "./QueuePanel";

const item = (id: string, requesterMemberId: string): QueueItem => ({
  runId: id, requesterMemberId, agentMemberId: "bot", instruction: id, error: null, priority: false,
});

describe("queue controls", () => {
  const view = (viewerId: string | null, manager: boolean) => renderToStaticMarkup(
    <QueueBoard
      queue={{ pending: [item("failed", "alice")], waiting: [item("first", "bob"), item("second", "bob")] }}
      members={[]} manager={manager} viewerId={viewerId} onAction={async () => {}}
    />,
  );

  it("shows manual collaboration controls to the requester and managers only, outside the message window", () => {
    const card: CollaborationCard = {
      status: "manual", direction: "outgoing", messageId: "history", id: "opaque", peerName: "对方",
      question: "项目进度", scope: "tasks", runId: "source", requesterMemberId: "alice", decisionId: "ticket",
      summary: "never expose", attempt: 2, waitMode: "hold", priority: "high",
    };
    const render = (viewerId: string | null, manager: boolean, cards: CollaborationCard[] = [card]) =>
      renderToStaticMarkup(<QueueBoard state={{
        group: { id: "g", groupKind: "chat", name: "local", workspacePath: "", ownerMemberId: "alice", adminMemberId: null, createdAt: 1 },
        messages: [], members: [], runs: [], collaborations: cards,
      }}
        queue={{ pending: [], waiting: [] }} members={[]} manager={manager} viewerId={viewerId} onAction={async () => {}} />);
    for (const html of [render("alice", false), render("bob", true), render(null, true)]) {
      expect(html).toContain("再请求一次");
      expect(html).toContain("结束协作");
      expect(html).toContain("项目进度");
      expect(html).not.toMatch(/never expose|ticket|opaque|history|source/);
    }
    const forwardedByAdmin = { ...card, depth: 2, requesterMemberId: undefined };
    expect(render(null, true, [forwardedByAdmin])).toContain("再请求一次");
    for (const html of [render("bob", false), render(null, false), render("alice", true, [card, card]),
      render("alice", false, [forwardedByAdmin]), render("alice", true, [{ ...card, depth: 4 }]),
      render("alice", true, [{ ...card, direction: "incoming" }]), render("alice", true, [{ ...card, status: "rejected" }]),
      render("alice", true, [{ ...card, decisionId: "" }])]) {
      expect(html).not.toMatch(/再请求一次|结束协作|never expose/);
    }
  });

  it("limits Git controls to authorized failures and omits private outputs", () => {
    const commit: AgentGitItem = {
      id: "opaque", runId: "source", action: "commit", status: "failed", agentMemberId: "cli",
      reason: "请核对<暂存区>", createdAt: 1, canRetry: true,
    };
    const render = (canManage: boolean, item: AgentGitItem) => renderToStaticMarkup(
      <QueueBoard queue={{ pending: [], waiting: [] }} members={[]} manager viewerId="alice" onAction={async () => {}}
        git={{ busy: false, view: { canManage, items: [item] }, update: async () => {} }} />,
    );
    expect(render(false, commit)).not.toContain("跳过操作");
    expect(render(false, commit)).not.toContain("重试操作");
    expect(render(false, { ...commit, canRetry: false })).not.toContain("不可重试");
    expect(render(true, commit)).toContain("重试操作");
    expect(render(true, commit)).toContain("请核对&lt;暂存区&gt;");
    const uncertain = render(true, { ...commit, canRetry: false });
    expect(uncertain).not.toContain("重试操作");
    expect(uncertain).toContain("跳过操作");
    const done = render(true, { ...commit, action: "diff", status: "completed", reason: "private output" });
    expect(done).not.toMatch(/重试操作|跳过操作|private output|opaque/);
  });

  it("restricts one-time push and merge approvals to complete previews and managers", () => {
    const approval = {
      workspacePath: "/secret/repo", sourceBranch: "feature", sourceSha: "a".repeat(40), targetBranch: "trunk",
      targetSha: null, destination: "https://git.example.com/project.git",
    };
    const push: AgentGitItem = {
      id: "ticket", runId: "original-run", agentMemberId: "cli", action: "push", status: "awaitingApproval",
      reason: "", canRetry: false, createdAt: 1, approval,
    };
    const render = (item: AgentGitItem, canManage = true, manager = true) => renderToStaticMarkup(
      <QueueBoard queue={{ pending: [], waiting: [] }} members={[]} manager={manager} viewerId="alice"
        onAction={async () => {}} git={{ busy: false, view: { canManage, items: [item] }, update: async () => {} }} />,
    );
    expect(render(push)).toContain("批准本次推送");
    expect(render(push)).toContain("拒绝本次操作");
    expect(render(push)).toContain("未连接远端");
    for (const hidden of [render(push, false), render(push, true, false), render({ ...push, status: "rejected" })]) {
      expect(hidden).not.toMatch(/批准本次推送|拒绝本次操作|secret|git\.example|original-run|feature/);
    }
    expect(render({ ...push, approval: null })).not.toContain("批准本次推送");
    for (const destination of ["https://user:token@example.com/repo", "https://example.com/repo?token", "file:///token"]) {
      expect(render({ ...push, approval: { ...approval, destination } })).not.toMatch(/token|批准本次推送/);
    }
    const merge = { ...push, action: "merge" as const, approval: { ...approval, destination: null } };
    expect(render(merge)).not.toContain("批准本次合并");
    expect(render({ ...merge, approval: { ...merge.approval, targetSha: "c".repeat(40) } })).toContain("批准本次合并");
  });

  it("only exposes the current requester's decisions", () => {
    const alice = view("alice", false);
    expect(alice).toContain("直接重试");
    expect(alice).toContain("终止本次需求");
    expect(alice).not.toContain("修改指令");
    const bob = view("bob", false);
    expect(bob).not.toContain("直接重试");
    expect(bob).toContain("取消任务");
    expect(bob).not.toContain("插队");
    expect(bob).not.toContain("拖动排序");
    expect(bob).not.toContain("清空等待队列");
    expect(view(null, false)).not.toContain("<button");
  });

  it("shows silent-run warnings to the group but restricts controls to the requester and managers", () => {
    const render = (viewerId: string, manager: boolean) => renderToStaticMarkup(
      <QueueBoard manager={manager} viewerId={viewerId} members={[]} onAction={async () => {}}
        queue={{ pending: [], waiting: [], running: {
          runId: "active", agentMemberId: "bot", requesterMemberId: "alice", appended: ["检查日志"], warningId: "warning",
        } }}
      />,
    );
    const observer = render("bob", false);
    expect(observer).toContain("5 分钟");
    expect(observer).toContain("检查日志");
    for (const label of ["继续等待", "立即停止", "暂停任务", "追加指令"]) {
      const action = `>${label}</button>`;
      expect(observer).not.toContain(action);
      expect(render("alice", false)).toContain(action);
      expect(render("owner", true)).toContain(action);
    }
  });

  it("protects Goal runs from edits while retaining cancellation and manual priority", () => {
    const queue = {
      pending: [], waiting: [{ ...item("next", "owner"), goalPriority: "high" as const }], goalRunIds: ["live", "next"],
      running: { runId: "live", agentMemberId: "bot", requesterMemberId: "owner", appended: [], warningId: "warning" },
    };
    const html = renderToStaticMarkup(
      <QueueBoard state={{
        group: { id: "g", groupKind: "project", name: "local", workspacePath: "/path", ownerMemberId: "owner", adminMemberId: "bot", createdAt: 1 },
        messages: [], members: [], runs: [], queue,
      }} queue={queue} members={[]} manager viewerId="owner" onAction={async () => {}} />,
    );
    expect(html).toContain("目标任务 · 高优先级");
    expect(html).not.toMatch(/修改指令|编辑任务|暂停任务|追加指令/);
    for (const label of ["继续等待", "立即停止", "取消任务", "插队"]) expect(html).toContain(`>${label}</button>`);
  });

  it("requires an explicit choice for resumable interruptions", () => {
    const html = renderToStaticMarkup(
      <QueueBoard manager={false} viewerId="alice" members={[]} onAction={async () => {}}
        queue={{ pending: [{ ...item("paused", "alice"), resumable: true, appended: ["检查日志"] }], waiting: [] }}
      />,
    );
    expect(html).toContain("恢复执行");
    expect(html).toContain("检查日志");
    expect(html).not.toContain("直接重试");
  });

  it("limits conflict decisions to the requester or managers and reserves a waiver for the creator", () => {
    const decisions = (viewerId: string, manager: boolean, creator = false) => renderToStaticMarkup(
      <QueueBoard manager={manager} creator={creator} viewerId={viewerId} members={[]} onAction={async () => {}}
        queue={{ pending: [{ ...item("conflict", "alice"), conflictKeywords: ["发布"] }], waiting: [] }}
      />,
    );
    const admin = decisions("owner", true);
    expect(admin).toContain("修改指令");
    expect(admin).toContain("取消任务");
    expect(admin).not.toContain("仅放行本次");
    expect(admin).not.toMatch(/重试|跳过|更换 Agent|终止本次需求/);
    expect(decisions("alice", false)).toContain("命中冲突关键词 · 发布");
    expect(decisions("alice", false)).toContain("修改指令");
    expect(decisions("alice", false)).toContain("取消任务");
    expect(decisions("alice", false)).not.toContain("仅放行本次");
    expect(decisions("bob", false)).toContain("命中冲突关键词 · 发布");
    expect(decisions("bob", false)).not.toContain("<button");
    expect(decisions("owner", true, true)).toContain("仅放行本次");
  });

  it("restricts reassignment of Wave planning and acceptance to the administrator", () => {
    const render = (waveStage: QueueItem["waveStage"]) => renderToStaticMarkup(
      <QueueBoard manager viewerId="owner" members={[]} onAction={async () => {}}
        queue={{ pending: [{ ...item("failed", "owner"), waveStage }], waiting: [] }}
      />,
    );
    for (const stage of ["plan", "check", "precheck"] as const) {
      expect(render(stage)).not.toContain("更换 Agent");
      expect(render(stage)).toContain("直接重试");
    }
    expect(render("work")).toContain("更换 Agent");
  });

  it("gives managers the whole queue and sort controls", () => {
    const manager = view("owner", true);
    for (const label of ["直接重试", "修改指令", "插队", "拖动排序", "上移", "下移", "清空等待队列"]) {
      expect(manager).toContain(label);
    }
  });
});

describe("Web queue endpoint", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("addresses Git actions independently of the task review and retry endpoints", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const view = { canManage: false, items: [] };
    const request = vi.fn(async () => Response.json(view));
    vi.stubGlobal("fetch", request);
    const { api } = await import("../api-web");
    expect(await api.listAgentGitActions("g/1")).toEqual(view);
    expect(await api.decideAgentGitAction("g/1", "op#2", "skip")).toEqual(view);
    expect(request).toHaveBeenNthCalledWith(1, "/api/groups/g%2F1/git-actions", expect.objectContaining({ method: "GET" }));
    expect(request).toHaveBeenNthCalledWith(2, "/api/groups/g%2F1/git-actions/op%232",
      expect.objectContaining({ method: "POST", body: JSON.stringify({ decision: "skip" }) }));
    await api.decideAgentGitAction("g/1", "ticket/3", "approve");
    expect(request).toHaveBeenNthCalledWith(3, "/api/groups/g%2F1/git-actions/ticket%2F3",
      expect.objectContaining({ method: "POST", body: JSON.stringify({ decision: "approve" }) }));
  });

  it("posts the action directly with an encoded group id", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const request = vi.fn(async () => Response.json("retry-id"));
    vi.stubGlobal("fetch", request);
    const { api } = await import("../api-web");
    const action = { action: "retry", groupId: "g/1", runId: "r", instruction: "check" } as const;
    expect(await api.queueAction(action)).toBe("retry-id");
    expect(request).toHaveBeenCalledWith("/api/groups/g%2F1/queue", expect.objectContaining({
      method: "POST", body: JSON.stringify(action),
    }));
    for (const decision of ["collab_retry", "collab_end"] as const) {
      const input = { groupId: "g/1", runId: "root", decisionId: "current", action: decision };
      await api.queueAction(input);
      expect(request).toHaveBeenLastCalledWith("/api/groups/g%2F1/queue", expect.objectContaining({
        method: "POST", body: JSON.stringify(input),
      }));
    }
  });
});
