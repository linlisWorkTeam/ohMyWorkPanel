import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { api as web } from "../api-web";
import { api as desktop } from "../api";
import { checkWorkerMentions, findMentionedMemberIds } from "../chat/mentions";
import { QueueBoard } from "../chat/QueuePanel";
import { runRoute } from "../chat/queueAccess";
import { MemberDetail } from "./MemberDetail";
import type { Group, GroupState, Member, QueueItem, TaskRun } from "../types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
afterEach(() => { invoke.mockReset(); vi.unstubAllGlobals(); });

const member = { id: "a/1", groupId: "g", kind: "agent", adapter: "codex", displayName: "Offline",
  isActive: true, runtimeStatus: "unavailable" } as Member;
const peer = { ...member, id: "b", displayName: "Peer", runtimeStatus: "ready" as const };
const human = { ...member, id: "u", displayName: "Human", kind: "user" as const, adapter: null };
const group = { id: "g", adminMemberId: member.id, groupKind: "project" } as Group;
const noop = () => {};
const members = [peer, human, member];

it("blocks all unavailable work before dispatch, but permits human-only messages and local commands", () => {
  const check = (text: string, ids = findMentionedMemberIds(text, members), current = group) =>
    () => checkWorkerMentions(text, ids, members, current);
  for (const text of ["@Offline 指令", "@Peer @Offline 指令", "@Offline @Peer 指令", "默认响应"]) {
    expect(check(text)).toThrow(/不可用.*重新检测/);
  }
  expect(check("收件人", [peer.id, member.id])).toThrow(/不可用.*重新检测/);
  expect(check("@Offline", [peer.id])).toThrow(/不可用.*重新检测/);
  for (const text of ["@Human 聊天", "@Peer 执行", "/board", "/approve", "/wave test"]) expect(check(text)).not.toThrow();
  expect(check("/board/file")).toThrow(/不可用/);
  expect(check("聊天", [], { ...group, groupKind: "chat", adminMemberId: null })).not.toThrow();
  expect(check("聊天", [], { ...group, groupKind: "chat" })).toThrow(/不可用/);
  const guide = { ...group, groupKind: "chat", adminMemberId: null, isSystem: true };
  const bot = { ...member, kind: "chatbot" as const, adapter: "chatbot-custom" };
  expect(() => checkWorkerMentions("hello", [], [bot], guide, true)).toThrow(/不可用/);
  for (const runtimeStatus of ["unknown", null, "ready"] as const) {
    expect(() => checkWorkerMentions("hello", [], [{ ...member, runtimeStatus }], group)).not.toThrow();
  }
});

it("keeps history, removal, configuration and detection while excluding unavailable task targets", async () => {
  const { dispatchableMember, availableMember } = await import("./memberForm");
  for (const worker of [member, { ...member, kind: "chatbot" as const, adapter: "chatbot-custom" }]) {
    expect(dispatchableMember(worker)).toBe(false);
    expect(availableMember(worker)).toBe(true);
    const detail = (admin: boolean) => render(<MemberDetail group={{ ...group, adminMemberId: peer.id }}
      member={worker} runs={[]} isAdmin={admin} detecting={false} onAdmin={noop} onRemove={noop} onClose={noop}
      onApiKey={noop} onError={noop} onDetect={noop} onModel={noop} />);
    for (const label of ["Offline", "不可用", "重新检测", "配置模型", "移出群"]) expect(detail(true)).toContain(label);
    expect(detail(false)).not.toContain(">重新检测<");
  }
  expect(dispatchableMember(human)).toBe(true);
  expect(dispatchableMember(peer)).toBe(true);
});

it("keeps decisions and stop controls without retrying, resuming or jumping to unavailable workers", () => {
  const item = { agentMemberId: member.id, instruction: "draft", requesterMemberId: human.id,
    priority: false, error: null, runId: "task" } as QueueItem;
  const view = (failed: boolean, roster = members) => render(<QueueBoard
    queue={{ pending: failed ? [item] : [], waiting: failed ? [] : [item] }} manager
    viewerId={human.id} members={roster} onAction={async () => {}} />);
  const failed = view(true);
  expect(failed).toMatch(/不可用.*重新检测/);
  expect(failed).not.toMatch(/直接重试|补充指令后重试|恢复执行/);
  for (const label of ["更换 Agent", "跳过", "终止本次需求"]) expect(failed).toContain(label);
  expect(view(false)).not.toContain(">插队<");
  expect(view(false)).toContain("取消任务");
  expect(view(true, [human, member])).toMatch(/<button[^>]*disabled[^>]*>更换 Agent/);
  const run = { id: "task", agentMemberId: member.id, status: "failed", groupId: "g" } as TaskRun;
  const state = { group, members, messages: [], runs: [run], queue: { waiting: [], pending: [item] } } as GroupState;
  expect(runRoute(state, run, human.id, true)).toBeNull();
  const running = { ...run, status: "running" as const };
  expect(runRoute({ ...state, runs: [running], queue: { pending: [], waiting: [], running: { ...item, appended: [], warningId: null } } },
    running, human.id, true)).toBe("legacy");
});

it("detects through an empty authenticated Web POST or the existing desktop command", async () => {
  const fetch = vi.fn().mockResolvedValueOnce(Response.json("ready")).mockResolvedValueOnce(Response.json("unavailable"))
    .mockResolvedValueOnce(Response.json("unknown"));
  vi.stubGlobal("fetch", fetch);
  invoke.mockResolvedValueOnce("ready");
  expect(await desktop.detectAgent(member.id)).toBe("ready");
  expect(invoke).toHaveBeenCalledExactlyOnceWith("detect_agent", { memberId: member.id });
  expect(await web.detectAgent(member.id)).toBe("ready");
  expect(await web.detectAgent(member.id)).toBe("unavailable");
  await expect(web.detectAgent(member.id)).rejects.toThrow();
  for (const [url, options] of fetch.mock.calls) {
    expect(url).toBe("/api/members/a%2F1/detect");
    expect(options).toMatchObject({ method: "POST", redirect: "error", cache: "no-store" });
    expect(options.body).toBeUndefined();
  }
});

it("keeps a running worker stoppable without offering another round of work", () => {
  const running = { runId: "task", agentMemberId: member.id, requesterMemberId: human.id, appended: [], warningId: null };
  const queue = { running, pending: [], waiting: [] };
  const state = { group, members, messages: [], runs: [], queue };
  const html = render(<QueueBoard state={state} queue={queue} manager viewerId={human.id} members={members}
    onAction={async () => {}} />);
  expect(html).toContain("立即停止");
  expect(html).not.toContain("追加指令");
});

it.each(["disabled", "missing"] as const)("handles legacy %s consistently across dispatch, history, queue and detection", async status => {
  const { dispatchableMember } = await import("./memberForm");
  const worker = { ...member, runtimeStatus: status };
  const roster = [peer, worker, human];
  const label = status === "disabled" ? "已禁用" : "不可用";
  expect(dispatchableMember(worker)).toBe(false);
  expect(() => checkWorkerMentions("default", [], roster, group)).toThrow(label);
  expect(() => checkWorkerMentions("@Peer @Offline", [peer.id, member.id], roster, group)).toThrow(label);
  const detail = render(<MemberDetail group={{ ...group, adminMemberId: peer.id }} member={worker} runs={[]}
    isAdmin detecting={false} onAdmin={noop} onRemove={noop} onClose={noop} onApiKey={noop}
    onError={noop} onDetect={noop} onModel={noop} />);
  expect(detail).toContain(label);
  expect(detail).toContain("移出群");
  expect(detail).toContain("配置模型");
  expect(detail.includes("重新检测")).toBe(status === "missing");
  expect(detail).not.toContain(">检测<");
  const item = { agentMemberId: member.id, instruction: "draft", requesterMemberId: human.id,
    priority: false, error: null, runId: "task" };
  const board = render(<QueueBoard queue={{ pending: [item], waiting: [] }}
    manager viewerId={human.id} members={roster} onAction={async () => {}} />);
  expect(board).not.toContain("直接重试");
  expect(board).toContain(label);
  expect(board.includes("重新检测")).toBe(status === "missing");
});
