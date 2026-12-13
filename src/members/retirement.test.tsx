import { ThemeProvider } from "../theme";
import { renderToStaticMarkup as render } from "react-dom/server";
import { expect, it, vi } from "vitest";
import { api } from "../api";
import { MemberDetail } from "./MemberDetail";
import { adminAction } from "./projectAdmin";
import { Roster } from "../shell/Roster";
import { findMentionedMemberIds } from "../chat/mentions";
import { runRoute } from "../chat/queueAccess";
import { RunControls } from "../chat/RunControls";
import { QueueBoard } from "../chat/QueuePanel";
import type { Group, GroupState, Member, RunningTask, TaskRun } from "../types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const group = { id: "g", name: "项目", groupKind: "project", ownerMemberId: "me", adminMemberId: "admin" } as Group;
const agent = { id: "a", displayName: "研发", kind: "agent", groupId: "g", isActive: true, adapter: "codex" } as Member;
const retiring: Member = { ...agent, runtimeStatus: "retiring" };
const running = { id: "r", groupId: group.id, agentMemberId: agent.id, status: "running", outputMessageId: "m" } as TaskRun;
const task: RunningTask = { runId: "r", agentMemberId: "a", requesterMemberId: "me", appended: [], warningId: null };
const noop = () => {};
const detail = (member: Member, isAdmin = true) => render(
  <MemberDetail member={member} group={group} isAdmin={isAdmin} runs={[running]} detecting={false}
    onClose={noop} onAdmin={noop} onRemove={noop} onModel={noop} onApiKey={noop} onDetect={noop} onError={noop} />,
);

it("uses separate desktop commands for deactivation and roster cleanup", async () => {
  await api.removeMember(group.id, agent.id);
  await api.purgeMember(group.id, agent.id);
  expect(invoke.mock.calls).toEqual(["remove_member", "purge_member"].map(cmd => [cmd, { groupId: group.id, memberId: agent.id }]));
});

for (const kind of ["agent", "chatbot"] as const) {
  it("keeps " + kind + " visible without exposing repeat removal, assignment or configuration", () => {
    const live = { ...agent, kind };
    const pending = { ...retiring, kind };
    expect(detail(live)).toContain("移出群");
    expect(detail(live)).toContain("从名册清除");
    expect(detail(live, false)).not.toMatch(/移出群|从名册清除/);
    expect(detail(pending)).toContain("待移除");
    expect(detail(pending)).not.toMatch(/移出群|从名册清除|更新 API Key|设为项目管理员|>检测<|<select/);
    expect(detail({ ...live, isActive: false })).toContain("从名册清除");
    expect(detail({ ...live, isActive: false })).not.toMatch(/移出群|更新 API Key|>检测<|<select/);
    expect(adminAction(group, pending)).toBeNull();
    expect(adminAction({ ...group, groupKind: "chat" }, pending)).toBeNull();
    const html = render(<Roster members={[pending]} runs={[running]} group={group} canManageMembers
      onAdmin={noop} onModel={noop} onDetect={noop} onRemove={noop} canChangeRun={() => true} onCancelRun={noop} />);
    expect(html).toContain("待移除");
  });
}

it("blocks new dispatch to the retiring worker without hiding output or disabling stop", async () => {
  const other = { ...agent, id: "b", displayName: "验证" };
  expect(findMentionedMemberIds("@研发 @验证", [retiring, other])).toEqual(["b"]);
  const { checkWorkerMentions } = await import("../chat/mentions");
  expect(() => checkWorkerMentions("@研发", [], [retiring, other])).toThrow("待移除");
  expect(() => checkWorkerMentions("测试", ["a"], [retiring, other])).toThrow();
  const state: GroupState = { group, members: [retiring], runs: [running], messages: [] };
  const html = render(<RunControls task={task} state={state} allowed onAction={async () => {}}>
    <p>实时输出</p>
  </RunControls>);
  expect(html).toContain("实时输出");
  expect(html).toContain("立即停止");
  expect(html).not.toMatch(/追加指令|暂停任务/);
  expect(runRoute(state, running, "me", true)).toBe("legacy");
  const failed: TaskRun = { ...running, status: "failed" };
  expect(runRoute({ ...state, runs: [failed] }, failed, "me", true)).toBeNull();
  const item = { ...task, instruction: "原指令", error: "历史失败", priority: false };
  const board = render(<QueueBoard queue={{ pending: [item], waiting: [{ ...item, runId: "q" }] }}
    members={state.members} manager viewerId="me" onAction={async () => {}} />);
  expect(board).toContain("历史失败");
  expect(board).not.toMatch(/直接重试|补充指令后重试|>插队</);
});

it("explains the effects of both choices before committing once, protects administrators and rejects stale requests", async () => {
  const { createWorkerRemoval } = await import("./retirement");
  const client = { removeMember: vi.fn(), purgeMember: vi.fn() };
  const submit = createWorkerRemoval(client);
  const confirm = vi.fn().mockReturnValue(false);
  for (const candidate of [retiring, { ...agent, id: "admin" }, { ...agent, groupId: "other" }, { ...agent, systemLocked: true }]) {
    expect(await submit(group, candidate, true, confirm)).toBe(false);
  }
  expect(confirm).not.toHaveBeenCalled();
  expect(await submit(group, agent, true, confirm)).toBe(false);
  expect(client.purgeMember).not.toHaveBeenCalled();
  confirm.mockReturnValue(true);
  const first = submit(group, agent, false, confirm);
  expect(await submit(group, agent, true, confirm)).toBe(false);
  expect(await first).toBe(true);
  expect(await submit(group, agent, true, confirm)).toBe(true);
  expect(client.removeMember).toHaveBeenCalledExactlyOnceWith("g", "a");
  expect(client.purgeMember).toHaveBeenCalledExactlyOnceWith("g", "a");
  for (const [message] of confirm.mock.calls) {
    for (const term of ["研发", "继续", "取消", "等待", "新任务", "历史"]) expect(message).toContain(term);
  }
});

it("retains live output and pending badges in both preview roster sections", async () => {
  const { PreviewWorkbench } = await import("../design/PreviewWorkbench");
  const members = [retiring, { ...retiring, id: "c", kind: "chatbot" as const, displayName: "助手" }];
  const message = { id: "m", groupId: group.id, senderMemberId: "a", content: "输出仍可见", status: "streaming",
    createdAt: 1, parentRunId: running.id };
  const current = { group, members, messages: [message], runs: [running], queue: { running: task, waiting: [], pending: [] } };
  const preview = render(<ThemeProvider><PreviewWorkbench current={current}
    groups={[group]} archived={[]} onlineUserIds={null} connected view="chat" goalBar={null}
    goalLabel={null} goalPage={null} knowledgePage={null} goalStrip={null} pendingGoalChange={false}
    senderMemberId="me" isAdmin onSelectGroup={noop} onCreateGroup={noop} onView={noop}
    quote={null} onQuote={noop} onSend={noop} onMember={noop} onReview={noop} queuePanel={null}
    versionNotice={() => null} versionMemberId={null} canChangeRun={() => true} onCancelRun={noop}
    onOpenSettings={noop} onRefresh={noop} /></ThemeProvider>);
  expect(preview).toContain("输出仍可见");
  expect(preview.match(/待移除/g)?.length).toBeGreaterThanOrEqual(2);
});
