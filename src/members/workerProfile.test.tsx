import { ThemeProvider } from "../theme";
import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { api as desktop } from "../api";
import { api as web } from "../api-web";
import { MemberProfiles, ProfileAvatar } from "../accounts/MemberProfile";
import { MemberDetail } from "./MemberDetail";
import type { Group, Member, TaskRun } from "../types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
afterEach(() => { invoke.mockReset(); vi.unstubAllGlobals(); });

const avatar = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAAAAACPAi4CAAAAG0lEQVR4nO3BgQAAAADDoPlT3+AEVQEAAAB8AxBAAAFGOA0dAAAAAElFTkSuQmCC";
const profile = { displayName: "研发", roleDescription: "项目开发", systemPrompt: "只供模型使用", avatar };
const group = { id: "g/1", name: "测试群", groupKind: "project", ownerMemberId: "me" } as Group;
const agent = { id: "a/1", groupId: group.id, kind: "agent", isActive: true, adapter: "codex",
  displayName: profile.displayName, roleDescription: profile.roleDescription } as Member;
const noop = () => {};
const detail = (member: Member, isAdmin = true, target = group, runs: TaskRun[] = []) =>
  render(<MemberDetail member={member} group={target} runs={runs} isAdmin={isAdmin} detecting={false}
    onClose={noop} onAdmin={noop} onRemove={noop} onModel={noop} onApiKey={noop} onDetect={noop} onError={noop} />);

it("separates public avatars from private reads and writes in both transports", async () => {
  const rows = [{ memberId: agent.id, avatar }];
  const extra = { ...profile, apiKey: "not sent", adapter: "codex" };
  const response = [{ ...rows[0], ...extra }];
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(response)).mockResolvedValueOnce(Response.json(extra))
    .mockResolvedValueOnce(Response.json(profile));
  vi.stubGlobal("fetch", fetch);
  invoke.mockResolvedValueOnce(response).mockResolvedValueOnce(extra).mockResolvedValueOnce(profile);
  for (const api of [desktop, web]) {
    expect(await api.listWorkerProfiles(group.id)).toEqual(rows);
    expect(await api.getWorkerProfile(group.id, agent.id)).toEqual(profile);
    expect(await api.updateWorkerProfile(group.id, agent.id, extra)).toEqual(profile);
  }
  const args = { groupId: group.id, memberId: agent.id };
  expect(invoke.mock.calls).toEqual([
    ["list_worker_profiles", { groupId: group.id }], ["get_worker_profile", args],
    ["update_worker_profile", { ...args, input: profile }],
  ]);
  const path = "/api/groups/g%2F1/members/a%2F1/profile";
  expect(fetch.mock.calls.map(([url]) => url)).toEqual(["/api/groups/g%2F1/worker-profiles", path, path]);
  for (const [, options] of fetch.mock.calls) {
    expect(options.cache).toBe("no-store");
    expect(options.redirect).toBe("error");
  }
  expect(fetch.mock.calls[2][1]).toMatchObject({ method: "PUT", body: JSON.stringify(profile) });
});

it("allows editing only an idle, unlocked worker by its own platform administrator", () => {
  for (const kind of ["agent", "chatbot"] as const) {
    const worker = { ...agent, kind };
    const otherRun = { groupId: group.id, agentMemberId: "another", status: "running" } as TaskRun;
    expect(detail(worker, true, group, [otherRun])).toContain("编辑成员资料");
    for (const html of [
      detail(worker, false), detail({ ...worker, groupId: "another" }), detail({ ...worker, kind: "user" }),
      detail({ ...worker, systemLocked: true }), detail({ ...worker, runtimeStatus: "retiring" }),
      detail({ ...worker, isActive: false }), detail(worker, true, { ...group, archived: true }),
      detail(worker, true, { ...group, isSystem: true }), detail(worker, true, group, [{ ...otherRun, agentMemberId: worker.id }]),
    ]) {
      expect(html).not.toMatch(/编辑成员资料|专属系统提示|只供模型使用/);
      expect(html).toContain(worker.roleDescription);
    }
  }
  expect(invoke).not.toHaveBeenCalled();
});

it("scopes public worker avatars by group and member ID even for duplicate display names and adapters", () => {
  const view = (member: Member) => render(<MemberProfiles.Provider value={{
    groupId: group.id, byMember: new Map(), workerAvatars: new Map([[agent.id, avatar]]), refresh: noop,
  }}><ProfileAvatar member={member} /></MemberProfiles.Provider>);
  expect(view(agent)).toContain(avatar);
  expect(view({ ...agent, kind: "chatbot" })).toContain(avatar);
  for (const patch of [{ id: "another" }, { groupId: "another" }, { kind: "user" as const }]) {
    expect(view({ ...agent, ...patch })).not.toContain(avatar);
  }
});

it("validates scalar lengths and PNG URLs without exposing invalid inputs", async () => {
  const { checkedWorkerProfile } = await import("./workerProfile");
  const full = { displayName: "😀".repeat(64), roleDescription: "角".repeat(4000), systemPrompt: "💡".repeat(8000), avatar: null };
  expect(checkedWorkerProfile({ ...full, displayName: " " + full.displayName + " " })).toEqual(full);
  for (const patch of [{ displayName: " \t" }, { displayName: "abc\n" }, { displayName: "😀".repeat(65) },
    { roleDescription: "abc\0" }, { systemPrompt: "\0" },
    { roleDescription: "角".repeat(4001) }, { systemPrompt: full.systemPrompt + "x" }, { avatar: "https://external.invalid" }]) {
    expect(() => checkedWorkerProfile({ ...profile, ...patch })).toThrow();
    await expect(desktop.updateWorkerProfile(group.id, agent.id, { ...profile, ...patch })).rejects.toThrow();
  }
  expect(invoke).not.toHaveBeenCalled();
});

it("uses a separate explicit save and warns that the private prompt goes to the model", async () => {
  const { WorkerProfileForm } = await import("./WorkerProfileEditor");
  const html = render(<WorkerProfileForm initial={profile} cancel={noop} save={async () => {}} />);
  for (const text of ["成员名称", "角色说明", "专属系统提示", "发送给模型", "密钥", "上传头像", "清除头像", "保存成员资料", "取消"]) {
    expect(html).toContain(text);
  }
  expect(html).toMatch(/autocomplete="off"/i);
  expect(html).toContain(avatar);
});

it("publishes the name, role and local avatar in each roster without loading private data", async () => {
  const { Roster } = await import("../shell/Roster");
  const { PreviewWorkbench } = await import("../design/PreviewWorkbench");
  const profiles = { groupId: group.id, byMember: new Map(), workerAvatars: new Map([[agent.id, avatar]]), refresh: noop };
  for (const view of [
    <Roster members={[agent]} runs={[]} group={group} canManageMembers={false} onAdmin={noop}
      onModel={noop} onDetect={noop} onRemove={noop} canChangeRun={() => false} onCancelRun={noop} />,
    <ThemeProvider><PreviewWorkbench current={{ group, members: [agent], messages: [], runs: [] }}
      groups={[group]} archived={[]} onlineUserIds={null} connected view="chat" goalBar={null}
      goalLabel={null} goalPage={null} knowledgePage={null} goalStrip={null} pendingGoalChange={false}
      senderMemberId="me" isAdmin={false} onSelectGroup={noop} onCreateGroup={noop} onView={noop}
      quote={null} onQuote={noop} onSend={noop} onMember={noop} onReview={noop} queuePanel={null}
      versionNotice={() => null} versionMemberId={null} canChangeRun={() => false} onCancelRun={noop}
      onOpenSettings={noop} onRefresh={noop} /></ThemeProvider>,
  ]) {
    const html = render(<MemberProfiles.Provider value={profiles}>{view}</MemberProfiles.Provider>);
    for (const text of [profile.displayName, profile.roleDescription, avatar]) expect(html).toContain(text);
    expect(html).not.toMatch(/编辑成员资料|专属系统提示|只供模型使用/);
  }
  expect(invoke).not.toHaveBeenCalled();
});
