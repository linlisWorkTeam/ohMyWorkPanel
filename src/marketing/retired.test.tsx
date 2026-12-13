import { ThemeProvider } from "../theme";
import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { api as desktop } from "../api";
import { api as legacy } from "../api-tauri";
import { api as web } from "../api-web";
import { PreviewWorkbench } from "../design/PreviewWorkbench";
import { ChatTranscript } from "../shell/ChatTranscript";
import type { Group, Member, Message } from "../types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
afterEach(() => { vi.unstubAllGlobals(); invoke.mockReset(); });
const noop = () => {};
const group = { id: "group", name: "项目群", groupKind: "project" } as Group;
const members = (["user", "agent", "chatbot"] as const).map(kind => ({
  kind, id: kind, displayName: kind, groupId: group.id, isActive: true,
} as Member));
const message = (senderMemberId: string, id: string, content: string): Message => ({
  id, groupId: group.id, senderMemberId, content, status: "completed", parentRunId: null, createdAt: 1,
});
const current = { group, members, runs: [], messages: [
  message("agent", "a", "[[MARKETING_CAMPAIGN:secret-campaign]]"),
  message("chatbot", "b", JSON.stringify({ v: 1, parts: [{ channel: "final", text: "[[MARKETING_INTERNAL:secret-internal:planning]]" }] })),
  message("user", "c", "[[MARKETING_INTERNAL:user-example:planning]]"),
  message("agent", "d", "说明 [[MARKETING_CAMPAIGN:inline-example]]"),
  message("agent", "e", "[[MARKETING_INTERNAL:invalid-stage:unknown]]"),
] };

it("disables all old transports locally, including read and export operations", async () => {
  const fetch = vi.fn(async () => Response.json({}));
  vi.stubGlobal("fetch", fetch);
  for (const api of [web, desktop, legacy]) {
    const results = await Promise.allSettled([
      api.createMarketingCampaign({ groupId: group.id, requestedBy: "user" }),
      api.listMarketingCampaigns(group.id), api.getMarketingCampaign("id"),
      api.reviseMarketingCampaign("id", "user", "意见"), api.approveMarketingCampaign("id", "user"),
      api.exportMarketingCampaign("id"),
    ]);
    for (const result of results) {
      expect(result.status).toBe("rejected");
      if (result.status === "rejected") expect(result.reason.message).toContain("已停用");
    }
  }
  expect(fetch).not.toHaveBeenCalled();
  expect(invoke).not.toHaveBeenCalled();
});

it("blocks the retired command before dispatch but leaves user discussion and paths intact", async () => {
  const fetch = vi.fn(async () => Response.json({}));
  vi.stubGlobal("fetch", fetch);
  invoke.mockResolvedValue({});
  for (const api of [web, desktop, legacy]) {
    for (const text of ["/market", "  /market 说明", "[引用消息 m]\n/market"]) {
      await expect(api.sendMessage("g", "user", text, [])).rejects.toThrow("该命令已停用。");
    }
  }
  expect(fetch).not.toHaveBeenCalled();
  expect(invoke).not.toHaveBeenCalled();
  for (const text of ["/market/notes.md", "/marketplace", "说明 /market 的旧行为"]) {
    await web.sendMessage("g", "user", text, []);
    await desktop.sendMessage("g", "user", text, []);
  }
  expect(fetch).toHaveBeenCalledTimes(3);
  expect(invoke).toHaveBeenCalledTimes(3);
});

it.each(["classic", "preview"])("keeps only static notices for legacy agent cards in %s", layout => {
  const html = layout === "classic"
    ? render(<ChatTranscript {...current} cardScope={current} viewerMemberId="user"
        canChangeRun={() => true} onRun={noop} onReview={noop} onQuote={noop} />)
    : render(<ThemeProvider><PreviewWorkbench current={current} groups={[group]} archived={[]}
        onlineUserIds={null} connected view="chat" goalBar={null}
        goalLabel={null} goalPage={null} knowledgePage={null} goalStrip={null} pendingGoalChange={false}
        senderMemberId="user" isAdmin onSelectGroup={noop} onCreateGroup={noop} onView={noop}
        quote={null} onQuote={noop} onSend={noop} onMember={noop} onReview={noop} queuePanel={null}
        versionNotice={() => null} versionMemberId={null} canChangeRun={() => true} onCancelRun={noop}
        onOpenSettings={noop} onRefresh={noop} onArchive={noop} /></ThemeProvider>);
  expect(html.match(/此历史卡片已停用。/g)).toHaveLength(2);
  expect(html).not.toMatch(/secret-campaign|secret-internal|生成宣传|>内容<|营销|marketing-progress/);
  for (const visible of ["user-example", "inline-example", "invalid-stage"]) expect(html).toContain(visible);
  expect(current.messages[0].content).toContain("secret-campaign");
});

it("does not offer to save retired commands from old version notices", async () => {
  const { default: WaitingRequests } = await import("../workflow/WaitingRequests");
  const view = (content: string) => render(<WaitingRequests state={current} actor="user" onStored={noop}
    onDismiss={noop} onVersions={noop} onSent={async () => {}} onBoard={noop}
    notice={{ groupId: group.id, message: "暂无版本", input: { senderMemberId: "user", content, mentionMemberIds: [] } }} />);
  expect(view("/market")).not.toContain("暂存需求");
  expect(view("/market/docs")).toContain("暂存需求");
});

it("recognizes only a standalone lower-case command after a valid optional reply header", async () => {
  const { isRetiredCommand } = await import("./retired");
  expect(isRetiredCommand("  [引用消息 reply]\r\n /market\ttext")).toBe(true);
  for (const text of ["/Market", "/market.data", "讨论 /market", "[引用消息 two words]\n/market",
    "[引用消息 " + "中".repeat(43) + "]\n/market", "[引用消息 [x]]\n/market"]) {
    expect(isRetiredCommand(text)).toBe(false);
  }
});
