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

const defaults = { memberId: worker.id, adapter: "codex", restricted: false };
const enabled = { ...defaults, restricted: true };
const input = { expectedAdapter: "codex", expectedRestricted: false, restricted: true };
const noop = () => {};
const detail = (member: Member, isAdmin = true, target = group, runs: TaskRun[] = []) => render(
  <MemberDetail member={member} group={target} runs={runs} isAdmin={isAdmin} detecting={false}
    onClose={noop} onAdmin={noop} onRemove={noop} onModel={noop} onApiKey={noop} onDetect={noop}
    onError={noop} onSetCliLimits={async () => enabled} />,
);

it("reads limits only when an administrator asks for an eligible idle CLI", () => {
  for (const adapter of ["codex", "claude-code", "cursor"]) {
    const target = { ...worker, adapter };
    expect(detail(target)).toContain("配置 CLI 限制");
    expect(detail(target)).not.toContain("启用原生限制");
    expect(detail(target, false)).not.toContain("配置 CLI 限制");
    for (const change of [{ systemLocked: true }, { runtimeStatus: "retiring" as const }, { groupId: "other" },
      { kind: "chatbot" as const }, { kind: "user" as const }, { isActive: false }]) {
      expect(detail({ ...target, ...change })).not.toContain("配置 CLI 限制");
    }
    for (const current of [{ ...group, archived: true }, { ...group, isSystem: true }]) {
      expect(detail(target, true, current)).not.toContain("配置 CLI 限制");
    }
    for (const status of ["running", "queued"]) {
      const task = { groupId: group.id, agentMemberId: worker.id, status } as TaskRun;
      expect(detail(target, true, group, [task])).toMatch(/<button[^>]*disabled[^>]*>配置 CLI 限制/);
    }
  }
  for (const adapter of ["custom", "mock", "connecter-remote", "dsh", "openclaw", "opencode"]) {
    expect(detail({ ...worker, adapter })).not.toContain("配置 CLI 限制");
  }
  expect(invoke).not.toHaveBeenCalled();
});

it("uses a dedicated adapter-bound endpoint and never changes panel permissions", async () => {
  invoke.mockResolvedValueOnce(defaults).mockResolvedValueOnce(enabled);
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(defaults)).mockResolvedValueOnce(Response.json(enabled));
  vi.stubGlobal("fetch", fetch);
  for (const api of [desktop, web]) {
    expect(await api.getMemberCliLimits(group.id, worker.id)).toEqual(defaults);
    expect(await api.setMemberCliLimits(group.id, worker.id, { ...input, gitActions: true } as typeof input)).toEqual(enabled);
    await expect(api.setMemberCliLimits(group.id, worker.id, { ...input, expectedAdapter: "dsh" })).rejects.toThrow();
  }
  const ids = { groupId: group.id, memberId: worker.id };
  expect(invoke.mock.calls).toEqual([
    ["get_member_cli_limits", ids], ["set_member_cli_limits", { ...ids, input }],
  ]);
  expect(fetch).toHaveBeenCalledTimes(2);
  for (const [url, options] of fetch.mock.calls) {
    expect(url).toBe("/api/groups/g%2F1/members/a%2F1/cli-limits");
    expect(options.cache).toBe("no-store");
    expect(options.redirect).toBe("error");
  }
  expect(fetch.mock.calls[1][1]).toMatchObject({ method: "PUT", body: JSON.stringify(input) });
});

it("does not use an invalid read or a stale adapter to unlock restrictions", async () => {
  const { cliLimitSession } = await import("./cliLimits");
  const read = vi.fn().mockResolvedValue(enabled);
  const save = vi.fn().mockResolvedValue(defaults);
  const session = cliLimitSession(worker, read);
  for (const data of [null, {}, { ...enabled, memberId: "other" }, { ...enabled, adapter: "cursor" },
    { ...enabled, restricted: 0 }, { ...enabled, restricted: "false" }]) {
    read.mockResolvedValueOnce(data);
    await expect(session.open()).rejects.toThrow();
    await expect(session.save(defaults, save)).rejects.toThrow();
  }
  const pending = session.open();
  session.cancel();
  expect(await pending).toBeNull();
  await expect(session.save(defaults, save)).rejects.toThrow();
  expect(save).not.toHaveBeenCalled();
  expect(await session.open()).toEqual(enabled);
  expect(await session.save(defaults, save)).toBe(true);
  expect(save).toHaveBeenCalledExactlyOnceWith(worker, { ...input, expectedRestricted: true, restricted: false });
  await session.open();
  save.mockResolvedValueOnce(enabled);
  await expect(session.save(defaults, save)).rejects.toThrow();
});

it("requires another read and decision after a concurrent change", async () => {
  const { cliLimitSession } = await import("./cliLimits");
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(defaults))
    .mockResolvedValueOnce(new Response("conflict", { status: 409 }));
  vi.stubGlobal("fetch", fetch);
  const session = cliLimitSession(worker, web.getMemberCliLimits);
  const update = (member: Member, value: typeof input) => web.setMemberCliLimits(member.groupId, member.id, value);
  await session.open();
  expect(await session.save(enabled, update)).toBe("conflict");
  await expect(session.save(enabled, update)).rejects.toThrow();
  expect(fetch).toHaveBeenCalledTimes(2);
});

it("describes only the current CLI's mode, scope and session consequences", async () => {
  const { CliLimitsForm } = await import("./MemberCliLimits");
  for (const [adapter, text] of [["codex", "只读沙箱"], ["cursor", "Ask"], ["claude-code", "Read、Glob、Grep"]]) {
    const html = render(<CliLimitsForm initial={{ ...enabled, adapter }} cancel={noop} save={noop} />);
    for (const label of [text, 'aria-label="CLI 限制"', "启用原生限制", "保存 CLI 限制", "取消", "面板工具",
      "独立", "系统隔离", "旧会话", "切换", "手动解除"]) expect(html).toContain(label);
    expect(html).toMatch(/<input[^>]*checked/);
    expect(html).toMatch(/<button[^>]*disabled[^>]*>保存 CLI 限制/);
  }
});
