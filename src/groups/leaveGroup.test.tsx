import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { EmptyHome } from "../components/furniture";
import { composerDraftKey } from "../hooks/useComposerDraft";
import { webAccounts as desktop } from "../api";
import { getAuthToken, setAuthToken, webAccounts } from "../api-web";
import type { Group, Member } from "../types";

const group = { id: "project/one", name: "项目甲", ownerMemberId: "owner" } as Group;
const member = { id: "mine", groupId: group.id, authUserId: "me", kind: "user", isActive: true } as Member;
const noop = () => {};

afterEach(() => {
  setAuthToken(null);
  vi.unstubAllGlobals();
});

it("only offers departure for a linked active web user, never via an administrator fallback", async () => {
  const { LeaveGroup } = await import("./LeaveGroup");
  const props = { group, members: [member], viewerId: "me", isAdmin: false, client: webAccounts, reset: noop };
  for (const isAdmin of [true, false]) {
    const base = { ...props, isAdmin };
    expect(render(<LeaveGroup {...base} />)).toContain("退出本群");
    expect(render(<LeaveGroup {...base} client={desktop} />)).toBe("");
    expect(render(<LeaveGroup {...base} group={{ ...group, isSystem: true }} />)).toBe("");
    expect(render(<LeaveGroup {...base} group={{ ...group, ownerMemberId: member.id }} />)).toBe("");
    for (const patch of [
      { kind: "agent" as const }, { authUserId: null }, { authUserId: "other" },
      { isActive: false }, { invitePending: true }, { groupId: "other" },
    ]) {
      expect(render(<LeaveGroup {...base} members={[{ ...member, ...patch }]} />)).toBe("");
    }
  }
});

it("explains the consequences before leaving and distinguishes platform-wide access", async () => {
  const { LeaveDialog } = await import("./LeaveGroup");
  for (const isAdmin of [true, false]) {
    const html = render(<LeaveDialog group={group} isAdmin={isAdmin} close={noop} confirm={async () => {}} />);
    for (const term of [group.name, "取消", "等待", "运行中", "历史", "确认退出", "草稿"]) expect(html).toContain(term);
    expect(html.includes("平台管理员")).toBe(isAdmin);
  }
});

it("keeps personal settings accessible without groups", () => {
  const empty = render(<EmptyHome onSettings={noop} />);
  expect(empty).toContain("暂未加入任何群");
  expect(empty).toContain("个人设置");
  expect(empty).not.toContain("新建群聊");
  expect(render(<EmptyHome canCreate onCreate={noop} />)).not.toContain("个人设置");
});

it("sends no identity, clears just this account's group draft after teardown, keeps the token", async () => {
  const { leaveGroup } = await import("./departure");
  const removeItem = vi.fn();
  const reset = vi.fn();
  setAuthToken("old");
  vi.stubGlobal("localStorage", { removeItem });
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(null));
  vi.stubGlobal("fetch", fetch);
  await leaveGroup(webAccounts, group.id, "me", reset);
  expect(fetch).toHaveBeenCalledExactlyOnceWith("/api/groups/project%2Fone/leave", expect.objectContaining({
    method: "POST", body: "{}", redirect: "error",
  }));
  expect(reset).toHaveBeenCalledOnce();
  expect(removeItem).toHaveBeenCalledExactlyOnceWith("lp.composer." + composerDraftKey(group.id, true, "me"));
  expect(reset).toHaveBeenCalledBefore(removeItem);
  expect(getAuthToken()).toBe("old");
});

it("does not clear the workspace on failed leave or after a different login", async () => {
  const { leaveGroup } = await import("./departure");
  const reset = vi.fn();
  setAuthToken("old");
  vi.stubGlobal("fetch", vi.fn().mockResolvedValueOnce(new Response("", { status: 403 }))
    .mockResolvedValueOnce(Response.json(null)));
  await expect(leaveGroup(webAccounts, group.id, "me", reset)).rejects.toThrow();
  const late = leaveGroup(webAccounts, group.id, "me", reset);
  setAuthToken("new");
  await expect(late).rejects.toThrow();
  expect(reset).not.toHaveBeenCalled();
  expect(getAuthToken()).toBe("new");
});

it("invalidates same-account tabs without affecting a new login or relying on cross-tab delivery", async () => {
  const { leaveGroup, watchDepartures } = await import("./departure");
  const listeners = new Map<string, Set<(data: string) => void>>();
  class Channel {
    name: string;
    constructor(name: string) {
      this.name = name;
      if (!listeners.has(name)) listeners.set(name, new Set());
      listeners.get(name)?.add(this.receive);
    }
    onmessage: ((event: { data: string }) => void) | null = null;
    receive = (data: string) => this.onmessage?.({ data });
    postMessage(data: string) { listeners.get(this.name)?.forEach(send => send(data)); }
    close() { listeners.get(this.name)?.delete(this.receive); }
  }
  vi.stubGlobal("BroadcastChannel", Channel);
  const client = { ...webAccounts, leave: async () => null };
  const local = vi.fn();
  const same = vi.fn();
  const other = vi.fn();
  const stop = watchDepartures("me", same);
  const stopOther = watchDepartures("other", other);
  await leaveGroup(client, group.id, "me", local);
  expect(local).toHaveBeenCalledOnce();
  expect(same).toHaveBeenCalledOnce();
  expect(other).not.toHaveBeenCalled();
  stop?.();
  stopOther?.();
  vi.stubGlobal("BroadcastChannel", class extends Channel {
    postMessage() { throw new Error("channel unavailable"); }
  });
  await leaveGroup(client, group.id, "me", local);
  expect(local).toHaveBeenCalledTimes(2);
});
