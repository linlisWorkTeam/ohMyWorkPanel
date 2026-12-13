import { renderToStaticMarkup as render } from "react-dom/server";
import { expect, it, vi } from "vitest";
import { GroupSettingsView } from "./GroupSettingsView";
import GroupRulesForm from "./GroupRulesForm";
import { MemberDetail } from "../members/MemberDetail";
import { ProjectWorkflowView } from "../workflow/ProjectWorkflowView";
import { AgentsPage } from "../design/PreviewPages";
import type { Group, Member } from "../types";

const noop = () => {};
const group = { id: "g", name: "归档群", archived: true, ownerMemberId: "owner", workspacePath: "/keep", groupKind: "project" } as Group;
const agent = { id: "bot", kind: "agent", groupId: "g", adapter: "codex", model: "keeper", displayName: "开发",
  isActive: true, createdAt: 1 } as Member;
const member = { ...agent, kind: "user" as const, id: "other", displayName: "受邀人", authUserId: "u" };
const pending = { ...member, id: "pending", displayName: "未加入", authUserId: null, invitePending: true };
const members = [agent, member, pending];

it("disables old workspace controls and environment checks even for administrators", () => {
  const props = { group, members, isAdmin: true, runs: [], onGroupPatch: noop, onMemberPatch: noop, onError: noop };
  const pages = [
    render(<GroupSettingsView {...props} />),
    render(<ProjectWorkflowView {...props} canManage />),
    render(<AgentsPage {...props} onlineUserIds={null} senderMemberId="owner" goalBar={null}
      light={false} onToggleLight={noop} onMember={noop} onRefresh={noop} onView={noop} />),
  ];
  for (const html of pages) {
    expect(html).not.toMatch(/更新群工作区|改工作区|server-path-picker|检测环境|配置与详情/);
  }
});

it("keeps rules and announcement readable, even when a stale response still allows editing", () => {
  const initial = { groupId: group.id, announcement: "历史公告", canEdit: true, reviewRules: [], conflictKeywords: ["冲突"] };
  for (const groupKind of ["chat", "project"]) {
    const html = render(<GroupRulesForm initial={initial} group={{ ...group, groupKind }} members={members} onSaved={noop} />);
    expect(html).toContain("历史公告");
    expect(html).toContain("群已归档，恢复后可修改。");
    expect(html).toMatch(/<fieldset[^>]*disabled/);
    expect(html).not.toMatch(/保存公告|保存群规则|添加审查规则/);
    if (groupKind === "project") expect(html).toContain("冲突");
  }
});

it("allows reading details but closes member management actions in an archive", () => {
  for (const target of [...members, { ...agent, kind: "chatbot" as const }]) {
    const html = render(<MemberDetail member={target} group={group} runs={[]} isAdmin canInvite
      detecting={false} onClose={noop} onDetect={noop} onAdmin={noop} onRemove={noop} onModel={noop}
      onApiKey={noop} onError={noop} />);
    expect(html).toContain(target.displayName);
    expect(html).not.toMatch(/更新 API Key|移出群|撤销邀请|设为管理员|取消管理员|<select|>检测</);
  }
});

it("keeps only access revocation for pending invitations and linked guests, never self or owner", async () => {
  const { ArchivedMemberList } = await import("./ArchivedAccess");
  const targets = [...members, { ...member, id: "owner" }, { ...member, id: "stale", isActive: false },
    { ...member, id: "me", authUserId: "self" }, { ...member, id: "outsider", groupId: "other" },
    { ...member, id: "local", authUserId: null }, { ...member, id: "system", systemLocked: true }];
  for (const web of [false, true]) {
    const html = render(<ArchivedMemberList group={group} viewerId="self" web={web} members={targets}
      busy={false} onRevoke={noop} onRemove={noop} />);
    expect(html.match(/移出群/g)).toHaveLength(1);
    expect(html.includes("撤销邀请")).toBe(web);
    expect(html).not.toMatch(/生成邀请|显示名称|复制邀请|关联已有账号|永久删除/);
  }
});

it("rechecks invitations before login or registration and preserves the invitation while archived", async () => {
  const { joinCurrentInvitation, invalidInviteNotice } = await import("../accounts/invitations");
  const preview = { valid: false, reason: "群已归档，请先恢复群。" };
  const client = { getInvitePreview: vi.fn().mockResolvedValue(preview),
    login: vi.fn(), register: vi.fn(), acceptInvite: vi.fn() };
  for (const mode of ["login", "register"] as const) {
    expect(await joinCurrentInvitation(client, mode, "code", "user", "secret")).toEqual({ blocked: preview });
  }
  expect(invalidInviteNotice(preview.reason)).toContain("群已归档");
  expect(invalidInviteNotice(preview.reason)).not.toContain("重新发送");
  expect(client.login).not.toHaveBeenCalled();
  expect(client.register).not.toHaveBeenCalled();
  expect(client.acceptInvite).not.toHaveBeenCalled();
});

it("keeps the archive controls limited to the original administrator role", async () => {
  const { ArchivedAccess } = await import("./ArchivedAccess");
  for (const web of [true, false]) {
    const props = { group, members, web, viewerId: "self", refresh: async () => {} };
    expect(render(<ArchivedAccess {...props} isAdmin={false} />)).toBe("");
    expect(render(<ArchivedAccess {...props} isAdmin />)).toContain(web ? "管理邀请" : "管理成员");
    expect(render(<ArchivedAccess {...props} isAdmin group={{ ...group, isSystem: true }} />)).toBe("");
  }
});

it("does not publish a session after an archive races a valid invitation preview", async () => {
  const { joinCurrentInvitation } = await import("../accounts/invitations");
  const blocked = { valid: false, reason: "群已归档，请先恢复群。" };
  for (const mode of ["login", "register"] as const) {
    const client = {
      getInvitePreview: vi.fn().mockResolvedValueOnce({ valid: true }).mockResolvedValueOnce(blocked),
      login: vi.fn().mockResolvedValue({ token: "unconfirmed" }),
      register: vi.fn().mockRejectedValue(new Error("403")),
      acceptInvite: vi.fn().mockRejectedValue(new Error("403")),
    };
    expect(await joinCurrentInvitation(client, mode, "code", "user", "secret")).toEqual({ blocked });
    expect(client.getInvitePreview).toHaveBeenCalledTimes(2);
    expect(client.acceptInvite).toHaveBeenCalledTimes(mode === "login" ? 1 : 0);
  }
});
