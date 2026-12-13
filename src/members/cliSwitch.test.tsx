import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { api as desktop } from "../api";
import { api as web } from "../api-web";
import { MemberDetail } from "./MemberDetail";
import type { Group, Member, TaskRun } from "../types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
afterEach(() => { invoke.mockReset(); vi.unstubAllGlobals(); });

const group = { id: "g/1", groupKind: "project", name: "项目" } as Group;
const agent = { id: "a/1", groupId: group.id, kind: "agent", isActive: true, adapter: "codex",
  displayName: "规划", roleDescription: "分工", model: "old", apiKeySet: true, executablePath: "/bin/old",
  workspacePath: "/data", apiUrl: "http://localhost" } as Member;
const input = { expectedAdapter: "codex", adapter: "dsh" };
const updated: Member = { ...agent, adapter: "dsh", apiKeySet: false, apiUrl: null, executablePath: null, model: null };
const noop = () => {};
const detail = (member: Member, isAdmin = true, target = group, runs: TaskRun[] = [], canEditSecrets = false) => render(
  <MemberDetail member={member} group={target} isAdmin={isAdmin} runs={runs} detecting={false}
    onClose={noop} onAdmin={noop} onRemove={noop} onModel={noop} onApiKey={noop} onError={noop}
    onDetect={noop} onSwitchCli={async () => {}} canEditSecrets={canEditSecrets} />,
);

it("offers only local CLI targets, permits migration from OpenClaw and never offers unavailable actions", () => {
  const html = detail(agent);
  expect(html).toContain("目标 CLI");
  expect(html).toContain("切换 CLI");
  expect(html).not.toContain("更新 API Key");
  for (const id of ["codex", "claude-code", "opencode", "dsh", "cursor"]) expect(html).toContain(`value="${id}"`);
  expect(html).not.toMatch(/value="(openclaw|mock|connecter-remote|custom)"/);
  expect(detail({ ...agent, adapter: "openclaw" })).toContain("目标 CLI");
  for (const patch of [{ adapter: "mock" }, { adapter: "custom" }, { adapter: "connecter-remote" },
    { kind: "chatbot" as const }, { groupId: "other" }, { isActive: false }, { systemLocked: true },
    { runtimeStatus: "retiring" as const }]) {
    expect(detail({ ...agent, ...patch })).not.toContain("目标 CLI");
  }
  expect(detail(agent, false)).not.toContain("目标 CLI");
  for (const patch of [{ archived: true }, { isSystem: true }]) {
    expect(detail(agent, true, { ...group, ...patch })).not.toContain("目标 CLI");
  }
  for (const status of ["running", "queued"] as const) {
    const task = { groupId: group.id, status, agentMemberId: agent.id } as TaskRun;
    expect(detail(agent, true, group, [task])).toMatch(/<select[^>]*disabled/);
    expect(detail(agent, true, group, [{ ...task, agentMemberId: "other" }])).not.toMatch(/<select[^>]*disabled/);
  }
});

it("binds CLI changes and member settings to the original adapter and never sends a key over HTTP", async () => {
  const setting = { expectedAdapter: "codex", field: "model" as const, value: "new" };
  const key = { ...setting, field: "apiKey" as const, value: "test-value" };
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(updated)).mockResolvedValueOnce(Response.json(agent));
  vi.stubGlobal("fetch", fetch);
  invoke.mockResolvedValueOnce(updated).mockResolvedValue(agent);
  const extra = { ...input, apiKey: "never-copy", executablePath: "/bin/old", model: "old" };
  for (const client of [desktop, web]) {
    expect(await client.switchMemberCli(group.id, agent.id, extra)).toEqual(updated);
    expect(await client.setMemberCliSetting(group.id, agent.id, setting)).toEqual(agent);
  }
  await expect(web.setMemberCliSetting(group.id, agent.id, key)).rejects.toThrow();
  await desktop.setMemberCliSetting(group.id, agent.id, key);
  const ids = { groupId: group.id, memberId: agent.id };
  expect(invoke.mock.calls).toEqual([
    ["switch_member_cli", { ...ids, input }], ["set_member_cli_setting", { ...ids, input: setting }],
    ["set_member_cli_setting", { ...ids, input: key }],
  ]);
  expect(fetch).toHaveBeenCalledTimes(2);
  const path = "/api/groups/g%2F1/members/a%2F1/";
  for (const [index, suffix, body] of [[0, "cli", input], [1, "cli-setting", setting]] as const) {
    const [url, options] = fetch.mock.calls[index];
    expect(url).toBe(path + suffix);
    expect(options.method).toBe("PUT");
    expect(options.redirect).toBe("error");
    expect(JSON.parse(options.body)).toEqual(body);
  }
});

it("confirms clearing every version and member-specific configuration, with no write on cancel or invalid input", async () => {
  const { confirmCliChange } = await import("./memberCli");
  const confirm = vi.fn().mockReturnValue(false);
  const change = vi.fn();
  const submit = (adapter: string) => confirmCliChange(group, agent, adapter, confirm, change);
  for (const id of ["codex", "openclaw", "mock", "custom", "connecter-remote", ""]) await submit(id);
  expect(confirm).not.toHaveBeenCalled();
  await submit("dsh");
  expect(change).not.toHaveBeenCalled();
  for (const term of [agent.displayName, "codex", "dsh", "所有版本", "会话", "密钥", "接口地址", "模型",
    "启动路径", "重新检测", "角色", "工作区", "历史", "共享登录", "原生限制", "手动解除"]) expect(confirm.mock.calls[0][0]).toContain(term);
  confirm.mockReturnValue(true);
  await submit("dsh");
  expect(change).toHaveBeenCalledExactlyOnceWith(agent, input);
});

it("serializes writes for one member only and drops stale responses after switching", async () => {
  const { createMemberWriter, applyMemberConfig, memberConfigKey } = await import("./memberCli");
  const write = createMemberWriter(noop);
  const save = vi.fn().mockResolvedValue(updated);
  const switched = write(agent, "dsh", save);
  await expect(write(agent, "codex", save)).rejects.toThrow();
  const peer = { ...agent, id: "another" };
  expect(await write(peer, peer.adapter, async () => peer)).toBe(peer);
  expect(await switched).toBe(updated);
  expect(save).toHaveBeenCalledTimes(1);
  expect(memberConfigKey(agent)).not.toEqual(memberConfigKey(updated));
  expect(memberConfigKey(agent)).not.toEqual(memberConfigKey({ ...agent, id: "another" }));
  expect(applyMemberConfig(updated, agent, agent)).toBe(updated);
  expect(applyMemberConfig(agent, agent, updated)).toMatchObject({ adapter: "dsh", apiKeySet: false, model: null });
  await expect(write(agent, "dsh", async () => agent)).rejects.toThrow();
  await expect(write(agent, "dsh", async () => ({ ...updated, id: "another" }))).rejects.toThrow();
});

it("allows member keys only for desktop Codex or a ChatBot and rejects unsafe model arguments", async () => {
  const local = (member: Member) => detail(member, true, group, [], true);
  expect(local(agent)).toContain("更新 API Key");
  const queued = detail(agent, true, group, [{ agentMemberId: agent.id, status: "queued" } as TaskRun], true);
  expect(queued).toMatch(/<input[^>]*type="password"[^>]*disabled/);
  expect(local({ ...agent, kind: "chatbot" })).toContain("更新 API Key");
  for (const adapter of ["claude-code", "cursor", "dsh", "opencode", "openclaw"]) {
    const html = local({ ...agent, adapter });
    expect(html).not.toContain("更新 API Key");
    expect(html).toContain("原生登录");
    await expect(desktop.setMemberCliSetting(group.id, agent.id, {
      expectedAdapter: adapter, field: "apiKey", value: "test-value",
    })).rejects.toThrow();
  }
  for (const value of ["-tool", "  --version", "model\n", "名".repeat(171)]) {
    await expect(desktop.setMemberCliSetting(group.id, agent.id, {
      expectedAdapter: "codex", field: "model", value,
    })).rejects.toThrow();
  }
  expect(invoke).not.toHaveBeenCalled();
});
