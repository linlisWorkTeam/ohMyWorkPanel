import { ThemeProvider } from "../theme";
import { renderToStaticMarkup as render } from "react-dom/server";
import { expect, it } from "vitest";
import type { Group, GroupState, Member, TaskRun } from "../types";
import { runRoute } from "../chat/queueAccess";
import { ChatTranscript } from "../shell/ChatTranscript";
import { PreviewWorkbench } from "../design/PreviewWorkbench";
import { VersionScope } from "../workflow/VersionScope";
import { VersionView } from "../workflow/VersionView";

const noop = () => {};
const group = { id: "g", name: "项目", groupKind: "project", archived: true } as Group;
const run: TaskRun = {
  id: "needs-review", groupId: "g", agentMemberId: "bot", rootMessageId: "origin", outputMessageId: "m",
  parentRunId: null, depth: 0, createdAt: 2, startedAt: 3, completedAt: 4, status: "awaiting_review",
  errorMessage: null, reviewStatus: "pending", reviewerMemberId: null,
};
const current: GroupState = {
  group, members: [{ id: "bot", groupId: "g", displayName: "历史成员", kind: "agent", isActive: false } as Member],
  runs: [run],
  messages: [{ id: "m", groupId: "g", content: "保留交付记录", createdAt: 4,
    senderMemberId: "bot", parentRunId: run.id, status: "completed" }],
  reworks: { [run.id]: { requesterMemberId: "me", originalRunId: run.id, round: 0, feedback: "审查记录" } },
};

it("never routes an archived review or retry even with the original requester's permission", () => {
  const restored = { ...current, group: { ...group, archived: false } };
  expect(runRoute(restored, run, "me", false)).toBe("legacy");
  expect(runRoute(current, run, "me", true)).toBeNull();
  const task = { ...run, status: "queued" as const };
  const queue = { pending: [], waiting: [{ runId: run.id, agentMemberId: "bot", requesterMemberId: "me",
    priority: false, instruction: "需求", error: null }] };
  expect(runRoute({ ...current, runs: [task], queue }, task, "me", false)).toBeNull();
  expect(runRoute({ ...restored, runs: [task], queue }, task, "me", false)).toBe("queue");
});

it("keeps historical output without review or reply controls in classic chat", () => {
  const html = render(<ChatTranscript {...current} cardScope={current} viewerMemberId="me"
    canChangeRun={() => true} onRun={noop} onReview={noop} onQuote={noop} onOpenRun={noop} />);
  expect(html).toContain("保留交付记录");
  expect(html).toContain("审查记录");
  expect(html).not.toMatch(/通过审阅|要求修改|引用回复|驳回|>通过</);
});

it("keeps review and queue actions out of archived preview chat with stale props", () => {
  const html = render(<ThemeProvider><PreviewWorkbench current={current} groups={[group]} archived={[group]}
    onlineUserIds={null} connected view="chat" goalBar={null}
    goalLabel={null} goalPage={null} knowledgePage={null} goalStrip={null} pendingGoalChange={false}
    senderMemberId="me" isAdmin onSelectGroup={noop} onCreateGroup={noop} onView={noop}
    quote={null} onQuote={noop} onSend={noop} onMember={noop} onReview={noop} queuePanel={<button>管理队列</button>}
    versionNotice={() => null} versionMemberId={null} canChangeRun={() => true} onCancelRun={noop}
    onOpenSettings={noop} onRefresh={noop} onArchive={noop} /></ThemeProvider>);
  expect(html).toContain("保留交付记录");
  expect(html).toContain("审查记录");
  expect(html).not.toMatch(/通过审阅|要求修改|管理队列/);
});

it("makes the version board read-only before an archived board request resolves", () => {
  const html = render(<VersionScope><VersionView group={group} members={current.members}
    senderMemberId="me" onError={noop} /></VersionScope>);
  expect(html).toContain("本群已归档，仅可查看版本历史。");
  expect(html).not.toMatch(/新建版本|版本发布|启动执行/);
});

it("presents only the group's returned tasks, including cancelled runs without a message", async () => {
  const { ArchivedRuns } = await import("./ArchivedRuns");
  const cancelled = { ...run, status: "cancelled" as const, outputMessageId: null, id: "early", createdAt: 1 };
  const runs = [cancelled, run, { ...run, id: "unrelated", groupId: "other" }];
  const html = render(<ArchivedRuns state={{ ...current, runs }} onOpen={noop} />);
  expect(html).toContain("历史成员");
  expect(html).toContain("已取消");
  expect(html).toContain('aria-label="查看运行 early"');
  expect(html.indexOf("查看运行 needs-review")).toBeLessThan(html.indexOf("查看运行 early"));
  expect(html).not.toMatch(/unrelated|批准|重试|插队/);
  expect(runs[0]).toBe(cancelled);
});
