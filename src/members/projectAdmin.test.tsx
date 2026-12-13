import { renderToStaticMarkup as render } from "react-dom/server";
import { expect, it, vi } from "vitest";
import { MemberDetail } from "./MemberDetail";
import type { Group, GroupState, Member } from "../types";

const group = { id: "g", groupKind: "project", name: "测试项目", ownerMemberId: "user", adminMemberId: "a" } as Group;
const agent = { id: "b", groupId: "g", kind: "agent", displayName: "开发", adapter: "codex", isActive: true } as Member;
const owner = { ...agent, id: "a", displayName: "规划" };
const members = [owner, agent];
const noop = () => {};
const detail = (member: Member, isAdmin = true, project = group) => render(
  <MemberDetail isAdmin={isAdmin} member={member} group={project} runs={[]} detecting={false} onClose={noop}
    onAdmin={noop} onRemove={noop} onModel={noop} onApiKey={noop} onDetect={noop} onError={noop} />,
);

it("offers a replacement to platform administrators without offering to remove or clear the current one", () => {
  expect(detail(agent)).toContain("设为项目管理员");
  expect(detail(owner)).not.toMatch(/移出群|取消管理员|设为项目管理员/);
  expect(detail(owner)).toContain("先改派");
  expect(detail(agent, false)).not.toContain("设为项目管理员");
  for (const patch of [{ archived: true }, { groupKind: "chat" }, { isSystem: true }]) {
    expect(detail(agent, true, { ...group, ...patch })).not.toContain("设为项目管理员");
  }
  for (const patch of [{ isActive: false }, { groupId: "other" }, { systemLocked: true }, { adapter: "openclaw" },
    { adapter: "mock" }, { adapter: "unknown" }, { kind: "chatbot" as const }, { kind: "user" as const }]) {
    expect(detail({ ...agent, ...patch })).not.toContain("设为项目管理员");
  }
});

it("offers the same protected action in member dialogs and preserves chat defaults", async () => {
  const { ProjectAdminAction, adminAction } = await import("./projectAdmin");
  const button = (member: Member, busy = false) => render(
    <ProjectAdminAction member={member} group={group} onAdmin={noop} busy={busy} />,
  );
  for (const adapter of ["codex", "claude-code", "cursor", "opencode", "dsh"]) {
    expect(button({ ...agent, adapter })).toContain("设为项目管理员");
  }
  expect(button(agent, true)).toContain("disabled");
  expect(button(owner)).toContain("先改派");
  expect(adminAction(group, owner)).toBeNull();
  const chat = { ...group, groupKind: "chat" };
  expect(adminAction(chat, owner)).toEqual({ id: null, label: "撤销默认响应" });
  expect(adminAction(chat, { ...agent, kind: "chatbot" })).toEqual({ id: agent.id, label: "设为默认响应" });
});

it("asks before committing once, does not consume a late response after navigation, and leaves chat independent", async () => {
  const { createAdminSetter } = await import("./projectAdmin");
  const state = { group: { ...group, adminMemberId: agent.id }, members } as GroupState;
  const update = vi.fn().mockResolvedValue(state);
  const busy = vi.fn();
  const submit = createAdminSetter(update, busy);
  const confirm = vi.fn().mockReturnValue(false);
  let selected = true;
  const input = { group, members, memberId: agent.id, isCurrent: () => selected, confirm };
  for (const memberId of [null, "a", "missing"]) {
    expect(await submit({ ...input, memberId })).toBeNull();
  }
  expect(confirm).not.toHaveBeenCalled();
  expect(await submit(input)).toBeNull();
  for (const term of [group.name, owner.displayName, agent.displayName, "A2A", "记忆", "不会启动任务"]) {
    expect(confirm.mock.calls[0][0]).toContain(term);
  }
  expect(update).not.toHaveBeenCalled();
  confirm.mockReturnValue(true);
  const submitted = submit(input);
  const repeated = submit(input);
  selected = false;
  expect(await repeated).toBeNull();
  expect(await submitted).toBeNull();
  expect(update).toHaveBeenCalledExactlyOnceWith(group.id, agent.id);
  expect(busy).toHaveBeenLastCalledWith(false);
  selected = true;
  expect(await submit(input)).toBe(state);
  const chat = { ...group, groupKind: "chat" };
  update.mockResolvedValueOnce({ group: { ...chat, adminMemberId: null } });
  confirm.mockClear();
  await submit({ ...input, group: chat, memberId: null });
  expect(update).toHaveBeenLastCalledWith(group.id, null);
  expect(confirm).not.toHaveBeenCalled();
});
