import { readFileSync } from "node:fs";
import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { api as desktop } from "../api";
import { api as web } from "../api-web";
import { _resetLiveOverlaysForTests, applyAgentModelsPayload } from "../agents/agentModels";
import { MemberDetail } from "./MemberDetail";
import { memberInput } from "./addMember";
import type { Group, Member, TaskRun } from "../types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
afterEach(() => { invoke.mockReset(); vi.unstubAllGlobals(); _resetLiveOverlaysForTests(); });

const group = { id: "g/1", groupKind: "project" } as Group;
const agent = { id: "a/1", groupId: group.id, kind: "agent", isActive: true, adapter: "cursor",
  displayName: "开发", model: "private/current" } as Member;
const bot: Member = { ...agent, kind: "chatbot", adapter: "chatbot-custom" };
const noop = () => {};
const detail = (member: Member, isAdmin = true, target = group, runs: TaskRun[] = []) => render(
  <MemberDetail member={member} group={target} runs={runs} isAdmin={isAdmin} detecting={false}
    onClose={noop} onAdmin={noop} onRemove={noop} onModel={noop} onApiKey={noop} onDetect={noop} onError={noop} />,
);

it("allows an administrator to configure the idle member's model, including a ChatBot", () => {
  for (const member of [agent, bot, ...["codex", "claude-code", "opencode", "openclaw"].map(adapter => ({ ...agent, adapter }))]) {
    expect(detail(member)).toContain("配置模型");
    expect(detail(member)).not.toContain("member-detail-model");
    expect(detail(member, false)).not.toContain("配置模型");
    for (const patch of [{ isActive: false }, { runtimeStatus: "retiring" as const }, { systemLocked: true },
      { groupId: "other" }, { kind: "user" as const }]) expect(detail({ ...member, ...patch })).not.toContain("配置模型");
    for (const patch of [{ archived: true }, { isSystem: true }]) {
      expect(detail(member, true, { ...group, ...patch })).not.toContain("配置模型");
    }
    for (const status of ["queued", "running"]) {
      const task = { status, groupId: group.id, agentMemberId: member.id } as TaskRun;
      expect(detail(member, true, group, [task])).toMatch(/<button[^>]*disabled[^>]*>配置模型/);
    }
  }
  for (const adapter of ["dsh", "mock", "custom", "connecter-remote"]) {
    expect(detail({ ...agent, adapter })).not.toContain("配置模型");
  }
});

it("binds a save or clear to the original model and adapter in desktop and Web", async () => {
  const saved = { ...agent, model: "manual/model" };
  const cleared = { ...saved, model: null };
  const input = { expectedAdapter: "cursor", expectedModel: "private/current", model: "manual/model" };
  const clear = { ...input, expectedModel: "manual/model", model: null };
  invoke.mockResolvedValueOnce(saved).mockResolvedValueOnce(cleared);
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(saved)).mockResolvedValueOnce(Response.json(cleared));
  vi.stubGlobal("fetch", fetch);
  for (const api of [desktop, web]) {
    expect(await api.setMemberModelChoice(group.id, agent.id, { ...input, model: " manual/model " })).toEqual(saved);
    expect(await api.setMemberModelChoice(group.id, agent.id, clear)).toEqual(cleared);
  }
  const ids = { groupId: group.id, memberId: agent.id };
  expect(invoke.mock.calls).toEqual([input, clear].map(value => ["set_member_model_choice", { ...ids, input: value }]));
  expect(fetch).toHaveBeenCalledTimes(2);
  for (const [i, body] of [input, clear].entries()) {
    const [url, options] = fetch.mock.calls[i];
    expect(url).toBe("/api/groups/g%2F1/members/a%2F1/model-choice");
    expect(options).toMatchObject({ method: "PUT", redirect: "error", cache: "no-store", body: JSON.stringify(body) });
  }
});

it("retains off-list choices across live catalog updates and uses blank for the provider default", async () => {
  const { ModelForm } = await import("./MemberModel");
  const form = (member: Member) => render(<ModelForm member={member} save={async () => {}} cancel={noop} />);
  for (const member of [agent, bot]) {
    const html = form(member);
    for (const text of ['aria-label="成员模型"', "模型名称", "保存模型", "取消", "<datalist", 'value="private/current"']) {
      expect(html).toContain(text);
    }
  }
  applyAgentModelsPayload({ adapters: { cursor: ["first", "second"] } });
  expect(form(agent)).toContain('value="private/current"');
  expect(form(agent)).toContain('<option value="first"');
  for (const model of [null, "default", ""]) {
    expect(form({ ...agent, model })).toMatch(/<input[^>]*list=[^>]*value=""/);
  }
});

it("does not silently select the first model on creation or carry a draft into a different tool", () => {
  const app = readFileSync("src/App.tsx", "utf8");
  expect(app).not.toContain("defaultModelForAdapter(");
  expect(app.match(/<ModelField\b/g)).toHaveLength(2);
  const common = { groupId: "g", displayName: "n", roleDescription: "" };
  const cli = { ...common, kind: "agent" as const, adapter: "codex" };
  const chatbot = { ...common, kind: "chatbot" as const, chatbotProvider: "custom" as const, apiKey: "fixture" };
  for (const member of [cli, chatbot]) {
    for (const model of [undefined, "", "  ", "default"]) expect(memberInput({ ...member, model }).model).toBeUndefined();
    expect(memberInput({ ...member, model: " vendor/extra " }).model).toBe("vendor/extra");
    for (const model of [" -p", "foo\n", "你".repeat(171)]) expect(() => memberInput({ ...member, model })).toThrow();
  }
  for (const adapter of ["mock", "dsh"]) expect(() => memberInput({ ...cli, adapter, model: "unsupported" })).toThrow();
});

it("rejects stale snapshots, preserves legacy expected values and updates only the chosen model", async () => {
  const { modelInput, applyModelChoice } = await import("./modelChoice");
  const input = modelInput({ ...agent, model: "default" }, "  next  ");
  expect(input).toEqual({ expectedAdapter: "cursor", expectedModel: "default", model: "next" });
  expect(modelInput({ ...bot, model: undefined }, "default")).toEqual({
    expectedAdapter: bot.adapter, expectedModel: null, model: null,
  });
  const response = { ...agent, model: "next", displayName: "stale" };
  expect(applyModelChoice(agent, agent, response)).toEqual({ ...agent, model: "next" });
  for (const patch of [{ id: "other" }, { adapter: "opencode" }, { model: "newer" }, { groupId: "other" }]) {
    const changed = { ...agent, ...patch };
    expect(applyModelChoice(changed, agent, response)).toEqual(changed);
    invoke.mockResolvedValueOnce({ ...response, ...patch });
    await expect(desktop.setMemberModelChoice(group.id, agent.id, input)).rejects.toThrow();
  }
});
