import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { api as desktop } from "../api";
import { api as web, setAuthToken } from "../api-web";
import { GroupDirectory, GroupProfileSettings } from "./GroupProfileSettings";
import type { Group } from "../types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
afterEach(() => { invoke.mockReset(); setAuthToken(null); vi.unstubAllGlobals(); });

const group = { id: "one/2", name: "同名项目", groupKind: "project", workspacePath: "/shared", archived: false } as Group;
const profile = { groupId: group.id, name: group.name, avatar: null, canManage: true, canEdit: true };
const snapshot = { groupId: group.id, name: group.name, workspacePath: group.workspacePath, archived: false,
  running: 0, queued: 0, waiting: 0, goals: 0, confirmation: "private-preview", blockedReason: null };

it("permits only explicit project managers, including archived projects, in the shared settings", () => {
  const view = (target: Group, row = profile) => {
    const value = { profiles: new Map([[target.id, row]]), onDeleted: vi.fn(), reload: vi.fn(), save: vi.fn() };
    return render(<GroupDirectory.Provider value={value}><GroupProfileSettings group={target} /></GroupDirectory.Provider>);
  };
  expect(view(group)).toContain("永久删除项目群");
  expect(view({ ...group, archived: true }, { ...profile, canEdit: false })).toContain("永久删除项目群");
  for (const patch of [{ isSystem: true }, { groupKind: "chat" }, { groupKind: "unknown" }, { id: "other" }]) {
    expect(view({ ...group, ...patch })).not.toContain("永久删除项目群");
  }
  expect(view(group, { ...profile, canManage: false })).not.toContain("永久删除项目群");
});

it("uses a dedicated preview and sends exactly its proof plus the entered name", async () => {
  const deleted = { groupId: group.id };
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(snapshot)).mockResolvedValueOnce(Response.json(deleted));
  vi.stubGlobal("fetch", fetch);
  invoke.mockResolvedValueOnce(snapshot).mockResolvedValueOnce(deleted);
  for (const client of [web, desktop]) {
    expect(await client.previewGroupDeletion(group.id)).toEqual(snapshot);
    expect(await client.deleteProjectGroup(group.id, group.name, snapshot.confirmation)).toEqual(deleted);
  }
  expect(fetch).toHaveBeenNthCalledWith(1, "/api/groups/one%2F2/deletion-preview",
    expect.objectContaining({ cache: "no-store", redirect: "error" }));
  expect(fetch).toHaveBeenNthCalledWith(2, "/api/groups/one%2F2", expect.objectContaining({
    method: "DELETE", body: JSON.stringify({ name: group.name, confirmation: snapshot.confirmation }),
  }));
  expect(invoke.mock.calls).toEqual([
    ["preview_group_deletion_cmd", { groupId: group.id }],
    ["delete_project_group_cmd", { groupId: group.id, name: group.name, confirmation: snapshot.confirmation }],
  ]);
});

it("prevents a wrong target, stale preview or missing confirmation even for idle groups", async () => {
  const { confirmDeletion } = await import("./groupDeletion");
  const client = { previewGroupDeletion: vi.fn(), deleteProjectGroup: vi.fn() };
  for (const patch of [{ groupId: "other" }, { name: "其他" }, { archived: true }, { workspacePath: "/other" },
    { queued: -1 }, { running: 1.5 }, { confirmation: null }, { confirmation: "" }, { blockedReason: "Git 操作中" }]) {
    await expect(confirmDeletion(client, group, { ...snapshot, ...patch }, group.name)).rejects.toThrow();
  }
  for (const name of ["", " " + group.name, "同名", "同名项目+"]) {
    await expect(confirmDeletion(client, group, snapshot, name)).rejects.toThrow();
  }
  expect(client.deleteProjectGroup).not.toHaveBeenCalled();
  client.deleteProjectGroup.mockRejectedValueOnce(new Error("409"));
  await expect(confirmDeletion(client, group, snapshot, group.name)).rejects.toThrow();
  expect(client.deleteProjectGroup).toHaveBeenCalledExactlyOnceWith(group.id, group.name, snapshot.confirmation);
  client.deleteProjectGroup.mockResolvedValueOnce({ groupId: "other" });
  await expect(confirmDeletion(client, group, snapshot, group.name)).rejects.toThrow();
});

it("discloses the group ID, shared path, counts, and preservation without revealing the proof", async () => {
  const { DeletionSummary } = await import("./ProjectDeletion");
  const props = { preview: { ...snapshot, running: 1, queued: 2, waiting: 3, goals: 4 },
    busy: false, cancel: vi.fn(), retry: vi.fn(), confirm: vi.fn() };
  const html = render(<DeletionSummary {...props} />);
  for (const label of [group.id, group.name, group.workspacePath, "运行中", "排队中", "待审任务", "活动目标",
    "不可恢复", "输入群名称", "消息", "邀请", "工作目录", "项目知识", "账号", "Git", "取消"]) expect(html).toContain(label);
  expect(html).not.toContain(snapshot.confirmation);
  expect(html).toMatch(/disabled=""[^>]*>确认永久删除/);
  const blocked = render(<DeletionSummary {...props} preview={{ ...snapshot, confirmation: null, blockedReason: "Git 操作中" }} />);
  expect(blocked).toContain("Git 操作中");
  expect(blocked).not.toContain("确认永久删除");
  expect(props.confirm).not.toHaveBeenCalled();
});

it("ignores a delayed successful web acknowledgement for a previous login", async () => {
  setAuthToken("old");
  vi.stubGlobal("fetch", vi.fn().mockResolvedValueOnce(Response.json({ groupId: group.id })));
  const result = web.deleteProjectGroup(group.id, group.name, snapshot.confirmation);
  setAuthToken("next");
  await expect(result).rejects.toThrow("会话已变更");
});

it("processes the event and response once, dropping only the deleted group's draft after teardown", async () => {
  const { deletionHandler } = await import("./groupDeletion");
  const removeItem = vi.fn();
  vi.stubGlobal("localStorage", { removeItem });
  for (const web of [true, false]) {
    removeItem.mockClear();
    const reset = vi.fn();
    const forget = vi.fn();
    const deleted = deletionHandler({ web, viewerId: web ? "account" : undefined, reset, forget, selected: () => group.id });
    deleted(group.id, "another");
    expect(removeItem).not.toHaveBeenCalled();
    deleted(group.id, web ? "account" : undefined);
    deleted(group.id);
    expect(reset).toHaveBeenCalledOnce();
    expect(reset).toHaveBeenCalledBefore(removeItem);
    expect(removeItem).toHaveBeenCalledExactlyOnceWith("lp.composer." + (web ? JSON.stringify(["account", group.id]) : group.id));
    deleted("other");
    expect(forget).toHaveBeenCalledWith("other");
    expect(reset).toHaveBeenCalledOnce();
  }
});
