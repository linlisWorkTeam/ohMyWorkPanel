import { ThemeProvider } from "../theme";
import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { api as web } from "../api-web";
import { api as desktop } from "../api";
import type { Group } from "../types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const group = { id: "one/1", name: "原名", groupKind: "project", workspacePath: "/keep" } as Group;
const avatar = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAAAAACPAi4CAAAAG0lEQVR4nO3BgQAAAADDoPlT3+AEVQEAAAB8AxBAAAFGOA0dAAAAAElFTkSuQmCC";
const first = { groupId: group.id, name: "同名", avatar, canEdit: true };
const second = { groupId: "two", name: "同名", avatar: null, canEdit: false };
const entries = [first, second];
const input = { name: "  同名  ", avatar };
const payload = { name: "同名", avatar };
afterEach(() => { invoke.mockReset(); vi.unstubAllGlobals(); });

it("uses distinct web and desktop APIs, keeping credentials and authorization out of the update body", async () => {
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(entries)).mockResolvedValueOnce(Response.json(first));
  vi.stubGlobal("fetch", fetch);
  invoke.mockResolvedValueOnce(entries).mockResolvedValueOnce(first);
  for (const client of [web, desktop]) {
    expect(await client.listGroupProfiles()).toEqual(entries);
    expect(await client.updateGroupProfile(group.id, { ...input, ...{ canEdit: true } })).toEqual(first);
  }
  expect(fetch).toHaveBeenNthCalledWith(1, "/api/group-profiles", expect.objectContaining({ cache: "no-store" }));
  expect(fetch).toHaveBeenNthCalledWith(2, "/api/groups/one%2F1/profile", expect.objectContaining({
    method: "PUT", body: JSON.stringify(payload), redirect: "error",
  }));
  expect(invoke.mock.calls).toEqual([
    ["list_group_profiles_cmd"], ["update_group_profile_cmd", { groupId: group.id, ...payload }],
  ]);
});

it("rejects control characters before trimming and accepts 64 Unicode characters", async () => {
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(first));
  vi.stubGlobal("fetch", fetch);
  for (const client of [web, desktop]) {
    for (const name of [" ", "\n名字", "你好\u0080", "🚀".repeat(65)]) {
      await expect(client.updateGroupProfile(group.id, { name, avatar: null })).rejects.toThrow();
    }
    await expect(client.updateGroupProfile(group.id, { name: "ok", avatar: "https://example.test/a" })).rejects.toThrow();
  }
  expect(invoke).not.toHaveBeenCalled();
  expect(fetch).not.toHaveBeenCalled();
  await web.updateGroupProfile(group.id, { name: "🚀".repeat(64), avatar: null });
  expect(fetch).toHaveBeenCalledOnce();
});

it("shows a read-only identity for archived, system and unauthorized groups", async () => {
  const { GroupDirectory, GroupProfileSettings, GroupProfileForm } = await import("./GroupProfileSettings");
  const value = { profiles: new Map(entries.map(row => [row.groupId, row])), save: vi.fn(), reload: vi.fn() };
  const show = (target: Group) => render(<GroupDirectory.Provider value={value}>
    <GroupProfileSettings group={target} />
  </GroupDirectory.Provider>);
  expect(show(group)).toContain("编辑群资料");
  expect(show(group)).toContain(avatar);
  for (const patch of [{ isSystem: true }, { archived: true }, { id: second.groupId }]) {
    expect(show({ ...group, ...patch })).not.toContain("编辑群资料");
  }
  expect(show({ ...group, id: second.groupId })).not.toContain(avatar);
  const form = render(<GroupProfileForm initial={first} cancel={vi.fn()} save={vi.fn()} />);
  for (const text of ["群名称", "上传群头像", "群头像预览", "清除头像", "取消", "保存群资料"]) expect(form).toContain(text);
  expect(value.save).not.toHaveBeenCalled();
});

it("never overwrites a newer profile with an old list, and never matches groups by name", async () => {
  const { createDirectory, projectGroup } = await import("./groupProfiles");
  const published = vi.fn();
  const client = { listGroupProfiles: vi.fn().mockResolvedValueOnce(entries), updateGroupProfile: vi.fn() };
  const source = createDirectory(client, published);
  await source.reload();
  let resolve!: (rows: typeof entries) => void;
  client.listGroupProfiles.mockReturnValueOnce(new Promise(done => { resolve = done; }));
  const late = source.reload();
  client.updateGroupProfile.mockResolvedValueOnce({ ...first, name: "after" });
  await source.save(first.groupId, { name: "after", avatar });
  resolve(entries);
  await late;
  const profiles = published.mock.calls.at(-1)?.[0];
  expect(projectGroup(group, profiles)).toEqual({ ...group, name: "after" });
  expect(projectGroup({ ...group, id: second.groupId }, profiles).name).toBe(second.name);
  expect(group.name).not.toBe("after");
  client.updateGroupProfile.mockResolvedValueOnce(second);
  await expect(source.save(first.groupId, payload)).rejects.toThrow();
});

it("rechecks a delayed save when a newer server event has already arrived", async () => {
  const { createDirectory } = await import("./groupProfiles");
  const published = vi.fn();
  const newer = { ...first, name: "newer" };
  const client = { listGroupProfiles: vi.fn().mockResolvedValue([newer]), updateGroupProfile: vi.fn() };
  const source = createDirectory(client, published);
  await source.reload();
  let resolve!: (row: typeof first) => void;
  client.updateGroupProfile.mockReturnValueOnce(new Promise(done => { resolve = done; }));
  const late = source.save(first.groupId, payload);
  await source.reload();
  resolve(first);
  await late;
  expect(published.mock.calls.at(-1)?.[0].get(first.groupId)).toEqual(newer);
});

it("keeps group icons and names in the active title, sidebar, and classic group settings", async () => {
  const { GroupDirectory } = await import("./GroupProfileSettings");
  const { projectGroup } = await import("./groupProfiles");
  const { GroupSettingsView } = await import("./GroupSettingsView");
  const { PreviewWorkbench } = await import("../design/PreviewWorkbench");
  const value = { profiles: new Map(entries.map(row => [row.groupId, row])), save: vi.fn(), reload: vi.fn() };
  const current = projectGroup(group, value.profiles);
  const noop = () => {};
  const preview = render(<GroupDirectory.Provider value={value}>
    <ThemeProvider><PreviewWorkbench current={{ group: current, members: [], messages: [], runs: [] }}
      groups={[current, { ...current, id: second.groupId }]} archived={[]} onlineUserIds={null} connected view="chat"
      goalBar={null} goalLabel={null} goalPage={null} knowledgePage={null} goalStrip={null} pendingGoalChange={false}
      senderMemberId={null} isAdmin={false} onSelectGroup={noop} onCreateGroup={noop} onView={noop}
      quote={null} onQuote={noop} onSend={noop} onMember={noop} onReview={noop} queuePanel={null}
      versionNotice={() => null} versionMemberId={null} canChangeRun={() => false} onCancelRun={noop}
      onOpenSettings={noop} onRefresh={noop} /></ThemeProvider>
  </GroupDirectory.Provider>);
  expect(preview).toContain('data-group-id="one/1"');
  expect(preview).toContain('data-group-id="two"');
  expect(preview.match(/class="group-profile-avatar"/g)).toHaveLength(2);
  expect(preview).toContain("同名");
  expect(preview).not.toContain("原名");
  const classic = render(<GroupDirectory.Provider value={value}>
    <GroupSettingsView group={current} members={[]} isAdmin={false} onGroupPatch={noop} onMemberPatch={noop} onError={noop} />
  </GroupDirectory.Provider>);
  expect(classic).toContain("编辑群资料");
  expect(classic).toContain(avatar);
});

it("ignores all unresolved requests once the workspace is replaced", async () => {
  const { createDirectory } = await import("./groupProfiles");
  const publish = vi.fn();
  const client = { listGroupProfiles: vi.fn().mockResolvedValue(entries), updateGroupProfile: vi.fn().mockResolvedValue(first) };
  const source = createDirectory(client, publish);
  const pending = [source.reload(), source.save(first.groupId, payload)];
  source.clear();
  await Promise.all(pending);
  expect(publish).not.toHaveBeenCalled();
  expect(client.listGroupProfiles).toHaveBeenCalledOnce();
});
