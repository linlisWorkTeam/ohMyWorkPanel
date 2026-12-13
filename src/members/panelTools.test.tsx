import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { api as desktop } from "../api";
import { api as web } from "../api-web";
import { MemberDetail } from "./MemberDetail";
import type { Group, Member, TaskRun } from "../types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
afterEach(() => { invoke.mockReset(); vi.unstubAllGlobals(); });

const group = { id: "g/1", groupKind: "project", name: "测试群" } as Group;
const worker = { id: "a/1", groupId: group.id, kind: "agent", isActive: true,
  adapter: "codex", displayName: "规划" } as Member;
const bot: Member = { ...worker, id: "bot", kind: "chatbot", adapter: "chatbot-custom" };
const permissions = { contextLookup: true, gitActions: false, crossGroup: true };
const disabled = { ...permissions, crossGroup: false };
const noop = () => {};
const detail = (member: Member, isAdmin = true, target = group, runs: TaskRun[] = []) => render(
  <MemberDetail member={member} group={target} runs={runs} isAdmin={isAdmin} detecting={false}
    onClose={noop} onAdmin={noop} onRemove={noop} onModel={noop} onApiKey={noop} onDetect={noop}
    onError={noop} onSetPanelTools={async () => disabled} />,
);

it("only shows an explicit, administrator-initiated read for eligible CLI and ChatBot members", () => {
  for (const member of [worker, bot, { ...worker, adapter: "dsh" }, { ...worker, adapter: "opencode" }]) {
    expect(detail(member)).toContain("配置面板工具");
    expect(detail(member)).not.toContain("保存面板工具权限");
    expect(detail(member, false)).not.toContain("配置面板工具");
    for (const patch of [{ systemLocked: true }, { runtimeStatus: "retiring" as const }, { groupId: "another" },
      { kind: "user" as const }, { isActive: false }]) {
      expect(detail({ ...member, ...patch })).not.toContain("配置面板工具");
    }
    for (const target of [{ ...group, archived: true }, { ...group, isSystem: true }]) {
      expect(detail(member, true, target)).not.toContain("配置面板工具");
    }
    for (const status of ["running", "queued"]) {
      const task = { groupId: group.id, agentMemberId: member.id, status } as TaskRun;
      expect(detail(member, true, group, [task])).toMatch(/<button[^>]*disabled[^>]*>配置面板工具/);
      expect(detail(member, true, group, [{ ...task, agentMemberId: "peer" }])).not.toMatch(/<button[^>]*disabled[^>]*>配置面板工具/);
    }
  }
  for (const adapter of ["custom", "mock", "connecter-remote"]) expect(detail({ ...worker, adapter })).not.toContain("配置面板工具");
  expect(detail({ ...bot, adapter: "connecter-remote" })).not.toContain("配置面板工具");
  expect(invoke).not.toHaveBeenCalled();
});

it("reads and updates one member with precisely three booleans over HTTP and IPC", async () => {
  invoke.mockResolvedValueOnce(permissions).mockResolvedValueOnce(disabled);
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(permissions)).mockResolvedValueOnce(Response.json(disabled));
  vi.stubGlobal("fetch", fetch);
  const input = { ...disabled, expected: permissions };
  for (const api of [desktop, web]) {
    expect(await api.getMemberPanelTools(group.id, worker.id)).toEqual(permissions);
    expect(await api.setMemberPanelTools(group.id, worker.id, input)).toEqual(disabled);
  }
  const ids = { groupId: group.id, memberId: worker.id };
  expect(invoke.mock.calls).toEqual([
    ["get_member_panel_tools", ids], ["set_member_panel_tools", { ...ids, input }],
  ]);
  expect(fetch).toHaveBeenCalledTimes(2);
  for (const [url, options] of fetch.mock.calls) {
    expect(url).toBe("/api/groups/g%2F1/members/a%2F1/panel-tools");
    expect(options.cache).toBe("no-store");
    expect(options.redirect).toBe("error");
  }
  expect(fetch.mock.calls[1][1]).toMatchObject({ method: "PUT", body: JSON.stringify(input) });
});

it("never treats a missing, damaged or cancelled read as permission to overwrite", async () => {
  const { panelToolSession } = await import("./panelTools");
  const save = vi.fn().mockResolvedValue(disabled);
  const load = vi.fn().mockResolvedValue(permissions);
  const session = panelToolSession(worker, load);
  await expect(session.save(disabled, save)).rejects.toThrow();
  for (const malformed of [null, {}, { gitActions: false }, { ...permissions, crossGroup: "yes" },
    { ...permissions, extra: true }, { ...permissions, gitActions: 0 }]) {
    load.mockResolvedValueOnce(malformed);
    await expect(session.open()).rejects.toThrow();
    await expect(session.save(disabled, save)).rejects.toThrow();
  }
  const old = session.open();
  session.cancel();
  expect(await old).toBeNull();
  await expect(session.save(disabled, save)).rejects.toThrow();
  expect(save).not.toHaveBeenCalled();
  expect(await session.open()).toEqual(permissions);
  expect(load).toHaveBeenLastCalledWith(group.id, worker.id);
  const submitted = session.save(disabled, save);
  await expect(session.save(disabled, save)).rejects.toThrow();
  expect(await submitted).toBe(true);
  expect(save).toHaveBeenCalledExactlyOnceWith(worker, { ...disabled, expected: permissions });
});

it("discards out-of-order responses and refuses to claim a mismatched save", async () => {
  const { panelToolSession } = await import("./panelTools");
  let finish!: (value: typeof permissions) => void;
  const slow = new Promise<typeof permissions>(resolve => { finish = resolve; });
  const load = vi.fn().mockResolvedValue(disabled).mockReturnValueOnce(slow);
  const session = panelToolSession(worker, load);
  const prior = session.open();
  expect(await session.open()).toEqual(disabled);
  finish(permissions);
  expect(await prior).toBeNull();
  await expect(session.save(permissions, async () => disabled)).rejects.toThrow();
  await session.open();
  const submitted = session.save(permissions, async () => permissions);
  session.cancel();
  expect(await submitted).toBe(false);
});

it("does not promote Git for a ChatBot even with tampered input or response", async () => {
  const { panelToolSession } = await import("./panelTools");
  const enabled = { ...permissions, gitActions: true };
  const load = vi.fn().mockResolvedValueOnce(enabled).mockResolvedValue(permissions);
  const save = vi.fn();
  const session = panelToolSession(bot, load);
  await expect(session.open()).rejects.toThrow();
  await session.open();
  await expect(session.save(enabled, save)).rejects.toThrow();
  expect(save).not.toHaveBeenCalled();
});

it("labels each checkbox and describes the scope, including ChatBot's disabled Git control", async () => {
  const { PanelToolsForm } = await import("./MemberPanelTools");
  for (const member of [worker, bot]) {
    const html = render(<PanelToolsForm member={member} initial={permissions} cancel={noop} save={noop} />);
    for (const text of ['aria-label="面板工具权限"', "项目上下文检索", "面板 Git 操作", "跨群协作",
      "取消", "保存面板工具权限", "群规则", "审批", "本机 CLI"]) expect(html).toContain(text);
    const inputs = html.match(/<input[^>]+>/g) ?? [];
    expect(inputs).toHaveLength(3);
    expect(inputs[0]).toContain("checked");
    expect(inputs[1]).not.toContain("checked");
    expect(inputs[1].includes("disabled")).toBe(member.kind === "chatbot");
    expect(inputs[2]).toContain("checked");
  }
});

it("sends the original snapshot on conflict and never replays a stale draft over revoked Git", async () => {
  const { panelToolSession } = await import("./panelTools");
  const previous = { ...permissions, gitActions: true };
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(previous))
    .mockResolvedValueOnce(new Response("conflict", { status: 409 }))
    .mockResolvedValueOnce(Response.json(permissions))
    .mockResolvedValueOnce(Response.json(disabled));
  vi.stubGlobal("fetch", fetch);
  const session = panelToolSession(worker, web.getMemberPanelTools);
  const update = vi.fn((member: Member, input: Parameters<typeof web.setMemberPanelTools>[2]) =>
    web.setMemberPanelTools(member.groupId, member.id, input));
  const draft = await session.open();
  if (!draft) throw new Error("missing draft");
  draft.crossGroup = false;
  expect(await session.save(draft, update)).toBe("conflict");
  expect(update).toHaveBeenCalledExactlyOnceWith(worker, { ...draft, expected: previous });
  await expect(session.save(draft, update)).rejects.toThrow();
  expect(await session.open()).toEqual(permissions);
  expect(update).toHaveBeenCalledTimes(1);
  expect(await session.save(disabled, update)).toBe(true);
  expect(update).toHaveBeenLastCalledWith(worker, { ...disabled, expected: permissions });
  expect(fetch).toHaveBeenCalledTimes(4);
});

it("invalidates a desktop snapshot on conflict and discards late conflict errors after cancellation", async () => {
  const { panelToolSession, panelToolsChanged } = await import("./panelTools");
  invoke.mockResolvedValueOnce(permissions).mockRejectedValueOnce(panelToolsChanged)
    .mockResolvedValueOnce(permissions).mockRejectedValueOnce(panelToolsChanged);
  const session = panelToolSession(worker, desktop.getMemberPanelTools);
  const update = (member: Member, input: Parameters<typeof desktop.setMemberPanelTools>[2]) =>
    desktop.setMemberPanelTools(member.groupId, member.id, input);
  await session.open();
  expect(await session.save(disabled, update)).toBe("conflict");
  await expect(session.save(disabled, update)).rejects.toThrow();
  await session.open();
  const late = session.save(disabled, update);
  session.cancel();
  expect(await late).toBe(false);
  expect(invoke).toHaveBeenCalledTimes(4);
});
