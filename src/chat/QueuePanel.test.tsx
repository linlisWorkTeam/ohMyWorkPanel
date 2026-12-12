import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { QueueItem } from "../types";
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
  });
});
