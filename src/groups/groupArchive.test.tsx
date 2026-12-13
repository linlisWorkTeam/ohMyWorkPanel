import { ThemeProvider } from "../theme";
import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { api as desktop } from "../api";
import { api as web } from "../api-web";
import type { Group } from "../types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const group = { id: "g/1", name: "同名群", groupKind: "project", archived: false } as Group;
const snapshot = { groupId: group.id, archived: true, running: 1, queued: 2, waiting: 3, goals: 4,
  confirmation: "opaque-secret", blockedReason: null };
const archived = { ...group, archived: true };
const noop = () => {};
afterEach(() => { invoke.mockReset(); vi.unstubAllGlobals(); });

it("uses the same target ID and explicit confirmation in both transports", async () => {
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(snapshot)).mockResolvedValueOnce(Response.json(archived));
  vi.stubGlobal("fetch", fetch);
  invoke.mockResolvedValueOnce(snapshot).mockResolvedValueOnce(archived);
  for (const client of [web, desktop]) {
    expect(await client.previewGroupArchive(group.id, true)).toEqual(snapshot);
    expect(await client.applyGroupArchive(group.id, true, snapshot.confirmation)).toEqual(archived);
  }
  expect(fetch).toHaveBeenNthCalledWith(1, "/api/groups/g%2F1/archive-preview?archived=true",
    expect.objectContaining({ cache: "no-store" }));
  expect(fetch).toHaveBeenNthCalledWith(2, "/api/groups/g%2F1/archive", expect.objectContaining({
    method: "PUT", body: JSON.stringify({ archived: true, confirmation: snapshot.confirmation }),
  }));
  expect(invoke.mock.calls).toEqual([
    ["preview_group_archive_cmd", { groupId: group.id, archived: true }],
    ["apply_group_archive_cmd", { groupId: group.id, archived: true, confirmation: snapshot.confirmation }],
  ]);
});

it("displays precise impact, supports cancellation and blocks unsafe changes without leaking the snapshot", async () => {
  const { ArchiveSummary } = await import("./ArchiveControl");
  const view = (preview: typeof snapshot | (Omit<typeof snapshot, "blockedReason"> & { blockedReason: string })) =>
    render(<ArchiveSummary preview={preview} busy={false} cancel={noop} confirm={noop} reload={noop} />);
  for (const target of [true, false]) {
    const html = view({ ...snapshot, archived: target });
    for (const label of ["运行中", "排队", "待审", "活动目标", "1", "2", "3", "4", "取消", "历史", "不会自动", target ? "确认归档" : "确认恢复"]) {
      expect(html).toContain(label);
    }
    expect(html).not.toContain(snapshot.confirmation);
  }
  const blocked = view({ ...snapshot, blockedReason: "Git 正在写入" });
  expect(blocked).toContain("Git 正在写入");
  expect(blocked).not.toContain("确认归档");
});

it("restricts controls to authorized group IDs, excluding system groups", async () => {
  const { canArchive } = await import("./groupArchive");
  const profile = { groupId: group.id, name: group.name, avatar: null, canEdit: true };
  expect(canArchive(group, profile)).toBe(true);
  expect(canArchive(archived, profile)).toBe(false);
  expect(canArchive(archived, { ...profile, canEdit: false, canManage: true })).toBe(true);
  expect(canArchive({ ...group, isSystem: true }, profile)).toBe(false);
  expect(canArchive(group, { ...profile, canEdit: false })).toBe(false);
  expect(canArchive(group, { ...profile, groupId: "other" })).toBe(false);
  expect(canArchive(group, undefined)).toBe(false);
});

it("never automatically replays after a conflict or error, instead returning a fresh preview", async () => {
  const { confirmArchive } = await import("./groupArchive");
  const changed = { ...snapshot, queued: 6, confirmation: "fresh" };
  for (const status of [403, 409, 500]) {
    const fetch = vi.fn().mockResolvedValueOnce(new Response("ignored", { status })).mockResolvedValueOnce(Response.json(changed));
    vi.stubGlobal("fetch", fetch);
    const result = await confirmArchive(web, group, snapshot);
    expect(result).toMatchObject({ preview: changed });
    if (status === 409) expect(result).toMatchObject({ notice: "群内工作已变化，请重新确认。" });
    expect(fetch).toHaveBeenCalledTimes(2);
    expect(fetch.mock.calls[1][0]).toContain("archive-preview");
  }
});

it("rejects mismatched, blocked and incomplete previews before any mutation", async () => {
  const { confirmArchive } = await import("./groupArchive");
  const client = { previewGroupArchive: vi.fn(), applyGroupArchive: vi.fn() };
  for (const patch of [{ groupId: "other" }, { archived: false }, { blockedReason: "busy" }, { confirmation: null }]) {
    await expect(confirmArchive(client, group, { ...snapshot, ...patch })).rejects.toThrow();
  }
  expect(client.applyGroupArchive).not.toHaveBeenCalled();
  client.applyGroupArchive.mockResolvedValueOnce(archived);
  expect(await confirmArchive(client, group, snapshot)).toEqual({ group: archived });
});

it("keeps archived chat and project history visible without composer or reply", async () => {
  const { PreviewWorkbench } = await import("../design/PreviewWorkbench");
  const { GroupDirectory } = await import("./GroupProfileSettings");
  const value = { profiles: new Map([[group.id, { groupId: group.id, name: group.name, avatar: null, canEdit: false, canManage: true }]]),
    save: vi.fn(), reload: vi.fn() };
  for (const groupKind of ["chat", "project"]) {
    const target = { ...archived, groupKind };
    const message = { id: "m", groupId: target.id, senderMemberId: "me", parentRunId: null, content: "归档消息", status: "completed", createdAt: 1 };
    const preview = render(<GroupDirectory.Provider value={value}>
      <ThemeProvider><PreviewWorkbench current={{ group: target, members: [], messages: [message], runs: [] }}
        groups={[target]} archived={[target]} onlineUserIds={null} connected view="chat" goalBar={null}
        goalLabel={null} goalPage={null} knowledgePage={null} goalStrip={null} pendingGoalChange={false}
        senderMemberId="me" isAdmin={false} onSelectGroup={noop} onCreateGroup={noop} onView={noop}
        quote={null} onQuote={noop} onSend={noop} onMember={noop} onReview={noop} queuePanel={null}
        versionNotice={() => null} versionMemberId={null} canChangeRun={() => false} onCancelRun={noop}
        onOpenSettings={noop} onRefresh={noop} onArchive={noop} /></ThemeProvider>
    </GroupDirectory.Provider>);
    expect(preview).toContain("归档消息");
    expect(preview).toContain("本群已归档，仅可查看历史。");
    expect(preview).toContain("恢复群组");
    expect(preview).not.toMatch(/<textarea|引用回复|发布第一个任务/);
    expect(preview.match(/data-group-id=/g)).toHaveLength(1);
  }
});

it("rechecks desktop changes and never resubmits a stale confirmation", async () => {
  const { confirmArchive, archiveChanged } = await import("./groupArchive");
  const fresh = { ...snapshot, running: 0, queued: 4, confirmation: "new" };
  invoke.mockRejectedValueOnce(archiveChanged).mockResolvedValueOnce(fresh);
  expect(await confirmArchive(desktop, group, snapshot)).toEqual({
    preview: fresh, notice: "群内工作已变化，请重新确认。",
  });
  expect(invoke.mock.calls).toEqual([
    ["apply_group_archive_cmd", { groupId: group.id, archived: true, confirmation: snapshot.confirmation }],
    ["preview_group_archive_cmd", { groupId: group.id, archived: true }],
  ]);
});

it("preserves saved profile and identity through archive and restore with duplicate names", async () => {
  const { createDirectory, projectGroup } = await import("./groupProfiles");
  const { canArchive, confirmArchive } = await import("./groupArchive");
  const one = { groupId: group.id, name: group.name, avatar: null, canEdit: true, canManage: true };
  const two = { ...one, groupId: "two", canManage: false, canEdit: false };
  const saved = { ...one, avatar: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAAAAACPAi4CAAAAG0lEQVR4nO3BgQAAAADDoPlT3+AEVQEAAAB8AxBAAAFGOA0dAAAAAElFTkSuQmCC" };
  const client = {
    listGroupProfiles: vi.fn().mockResolvedValueOnce([one, two]).mockResolvedValueOnce([{ ...saved, canEdit: false }, two])
      .mockResolvedValueOnce([two, saved]),
    updateGroupProfile: vi.fn().mockResolvedValueOnce(saved),
    previewGroupArchive: vi.fn(),
    applyGroupArchive: vi.fn().mockResolvedValueOnce(archived).mockResolvedValueOnce(group),
  };
  const publish = vi.fn();
  const profiles = () => publish.mock.calls.at(-1)?.[0];
  const source = createDirectory(client, publish);
  await source.reload();
  await source.save(group.id, saved);
  await confirmArchive(client, group, snapshot);
  await source.reload();
  expect(canArchive(archived, profiles().get(group.id))).toBe(true);
  expect(canArchive({ ...archived, id: "two" }, profiles().get("two"))).toBe(false);
  const restore = { ...snapshot, archived: false, confirmation: null, queued: 0, waiting: 0, goals: 0, running: 0 };
  expect(await confirmArchive(client, archived, restore)).toEqual({ group });
  await source.reload();
  expect(projectGroup(group, profiles())).toEqual(group);
  expect(profiles().get(group.id)).toEqual(saved);
  expect(profiles().get("two")).toEqual(two);
  expect(client.applyGroupArchive.mock.calls).toEqual([[group.id, true, snapshot.confirmation], [group.id, false, null]]);
});
