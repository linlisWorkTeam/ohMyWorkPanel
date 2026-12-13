import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { api as desktop } from "../api";
import { api as web } from "../api-web";
import type { Group, Member, TaskRun } from "../types";
import { MemberDetail } from "./MemberDetail";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
afterEach(() => { invoke.mockReset(); vi.unstubAllGlobals(); });

const group = { id: "g/1", groupKind: "project", name: "项目" } as Group;
const member = { id: "a/1", groupId: group.id, kind: "agent", isActive: true, adapter: "codex",
  displayName: "策划", roleDescription: "项目规划", model: "chosen" } as Member;
const high = { memberId: member.id, adapter: "codex", effort: "high" as const };
const cleared = { ...high, effort: null };
const noop = () => {};
const detail = (target: Member, isAdmin = true, project = group, runs: TaskRun[] = []) => render(
  <MemberDetail member={target} group={project} isAdmin={isAdmin} runs={runs} detecting={false}
    onClose={noop} onAdmin={noop} onRemove={noop} onModel={noop} onApiKey={noop} onError={noop}
    onDetect={noop} onSetEffort={async () => high} />,
);

it("does not read on mount and exposes only supported, idle, permitted effort editors", () => {
  for (const adapter of ["codex", "claude-code", "opencode"]) {
    expect(detail({ ...member, adapter })).toContain("配置推理强度");
  }
  for (const patch of [{ kind: "chatbot" as const }, { adapter: "cursor" }, { adapter: "dsh" }, { adapter: "openclaw" },
    { adapter: "custom" }, { adapter: "mock" }, { adapter: "connecter-remote" }, { groupId: "other" }, { isActive: false },
    { runtimeStatus: "retiring" as const }, { systemLocked: true }]) {
    expect(detail({ ...member, ...patch })).not.toContain("配置推理强度");
  }
  expect(detail(member, false)).not.toContain("配置推理强度");
  for (const project of [{ ...group, archived: true }, { ...group, isSystem: true }]) {
    expect(detail(member, true, project)).not.toContain("配置推理强度");
  }
  for (const status of ["running", "queued"] as const) {
    const task = { groupId: group.id, status, agentMemberId: member.id } as TaskRun;
    expect(detail(member, true, group, [task])).toMatch(/<button[^>]*disabled[^>]*>配置推理强度/);
    expect(detail(member, true, group, [{ ...task, agentMemberId: "other" }])).not.toMatch(/<button[^>]*disabled[^>]*>配置推理强度/);
  }
  expect(invoke).not.toHaveBeenCalled();
});

it("keeps the member ID and expected adapter on both transports and sends explicit null to clear", async () => {
  const fetch = vi.fn();
  vi.stubGlobal("fetch", fetch);
  for (const row of [cleared, high, cleared]) {
    invoke.mockResolvedValueOnce(row);
    fetch.mockResolvedValueOnce(Response.json(row));
  }
  const input = { expectedAdapter: "codex", effort: "high" as const };
  const reset = { expectedAdapter: "codex", effort: null };
  for (const client of [web, desktop]) {
    expect(await client.getMemberEffort(group.id, member.id)).toEqual(cleared);
    expect(await client.setMemberEffort(group.id, member.id, input)).toEqual(high);
    expect(await client.setMemberEffort(group.id, member.id, reset)).toEqual(cleared);
  }
  const ids = { groupId: group.id, memberId: member.id };
  expect(invoke.mock.calls).toEqual([
    ["get_member_effort", ids], ["set_member_effort", { ...ids, input }], ["set_member_effort", { ...ids, input: reset }],
  ]);
  expect(fetch).toHaveBeenCalledTimes(3);
  for (const [url, options] of fetch.mock.calls) {
    expect(url).toBe("/api/groups/g%2F1/members/a%2F1/effort");
    expect(options.cache).toBe("no-store");
    expect(options.redirect).toBe("error");
  }
  for (const [i, body] of [[1, input], [2, reset]] as const) {
    expect(fetch.mock.calls[i][1].method).toBe("PUT");
    expect(JSON.parse(fetch.mock.calls[i][1].body)).toEqual(body);
  }
});

it("rejects malformed results, unexpected adapters and stale targets", async () => {
  const { readEffort } = await import("./effort");
  for (const bad of [{ ...high, adapter: "claude-code" }, { ...high, effort: "auto" },
    { ...high, memberId: "peer" }, { ...high, effort: undefined }]) {
    invoke.mockResolvedValueOnce(bad);
    await expect(readEffort(desktop, member)).rejects.toThrow();
  }
  invoke.mockResolvedValueOnce(cleared);
  await expect(desktop.setMemberEffort(group.id, member.id, {
    expectedAdapter: "codex", effort: "high",
  })).rejects.toThrow();
  await expect(desktop.setMemberEffort(group.id, member.id, { expectedAdapter: "cursor", effort: "high" })).rejects.toThrow();
  expect(invoke).toHaveBeenCalledTimes(5);
});

it("offers defaults and three tiers but only clearing on OpenCode without a valid explicit model", async () => {
  const { EffortForm } = await import("./MemberEffort");
  const { effortInput } = await import("./effort");
  const form = (target: Member) => render(<EffortForm member={target} initial="high" cancel={noop} save={async () => {}} />);
  const open = { ...member, adapter: "opencode" };
  for (const model of ["", "/model", "vendor/", "vendor//model", "model", "provider/model#high",
    "provider/model name", "provider/\u0001", "-vendor/model"]) {
    const target = { ...open, model };
    expect(form(target)).toContain("provider/model");
    expect(form(target)).toContain('value=""');
    expect(form(target)).not.toMatch(/value="(low|medium|high)"/);
    expect(() => effortInput(target, "low")).toThrow();
    expect(effortInput(target, null)).toEqual({ expectedAdapter: "opencode", effort: null });
  }
  for (const target of [member, { ...member, adapter: "claude-code" }, { ...open, model: "provider/vendor/model" }]) {
    const html = form(target);
    for (const text of ["推理强度", "默认", "低", "中", "高", "保存推理强度", "取消", "模型支持", "不会自动切换模型"]) {
      expect(html).toContain(text);
    }
    expect(html).toMatch(/value="high"[^>]*selected/);
  }
});

it("serializes effort writes with CLI changes but keeps two users of the same CLI independent", async () => {
  const { createMemberWriter } = await import("./memberCli");
  const writer = createMemberWriter(noop);
  const peer = { ...member, id: "peer" };
  const switched = vi.fn().mockResolvedValue({ ...member, adapter: "opencode" });
  const saving = writer.exclusive(member, async () => high);
  await expect(writer(member, "opencode", switched)).rejects.toThrow();
  expect(switched).not.toHaveBeenCalled();
  expect(await writer(peer, peer.adapter, async () => peer)).toEqual(peer);
  expect(await saving).toEqual(high);
});

it("can reset an unreadable setting only after confirmation using this member and original adapter", async () => {
  const { resetEffort } = await import("./effort");
  const confirm = vi.fn().mockReturnValue(false);
  const save = vi.fn().mockResolvedValue(cleared);
  await resetEffort(member, confirm, save);
  expect(save).not.toHaveBeenCalled();
  expect(confirm.mock.calls[0][0]).toContain(member.displayName);
  expect(confirm.mock.calls[0][0]).toContain("codex");
  confirm.mockReturnValue(true);
  expect(await resetEffort(member, confirm, save)).toBe(true);
  expect(save).toHaveBeenCalledExactlyOnceWith(member, { expectedAdapter: "codex", effort: null });
});
