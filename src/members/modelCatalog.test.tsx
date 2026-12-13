import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { api as desktop } from "../api";
import { api as web } from "../api-web";
import { _resetLiveOverlaysForTests, applyAgentModelsPayload } from "../agents/agentModels";
import { ModelField, ModelForm } from "./MemberModel";
import { modelSuggestions } from "./modelChoice";
import type { Member } from "../types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
afterEach(() => { invoke.mockReset(); vi.unstubAllGlobals(); _resetLiveOverlaysForTests(); });

const member = { id: "a/1", groupId: "g/1", kind: "chatbot", adapter: "chatbot-custom",
  model: "saved/outside" } as Member;
const ids = { groupId: member.groupId, memberId: member.id };
const input = { expectedAdapter: "chatbot-custom" };
const live = { memberId: member.id, adapter: "chatbot-custom", source: "live" as const, models: ["fixture/model"] };
const fallback = { ...live, source: "fallback" as const, models: [] };
const noop = () => {};

it("offers one explicit refresh on the edit form, never on creation or on open", () => {
  const fetch = vi.fn();
  vi.stubGlobal("fetch", fetch);
  const form = render(<ModelForm member={member} save={async () => {}} cancel={noop} />);
  expect(form).toMatch(/<button[^>]*type="button"[^>]*>刷新候选/);
  expect(form).toContain('value="saved/outside"');
  expect(render(<ModelForm member={member} busy save={async () => {}} cancel={noop} />))
    .toMatch(/<button[^>]*disabled[^>]*>刷新候选/);
  const create = render(<ModelField adapter={member.adapter} value="" onChange={noop} />);
  expect(create).not.toContain("刷新候选");
  expect(invoke).not.toHaveBeenCalled();
  expect(fetch).not.toHaveBeenCalled();
});

it("sends only the saved adapter, never a URL, key, model or draft to the HTTP and desktop commands", async () => {
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(live));
  invoke.mockResolvedValueOnce(live);
  vi.stubGlobal("fetch", fetch);
  const draft = { ...input, apiUrl: "https://example.invalid", apiKey: "fixture", model: "draft" };
  for (const api of [desktop, web]) {
    expect(await api.refreshMemberModelCatalog(member.groupId, member.id, draft)).toEqual(live);
  }
  expect(invoke).toHaveBeenCalledExactlyOnceWith("refresh_member_model_catalog", { ...ids, input });
  expect(fetch).toHaveBeenCalledExactlyOnceWith("/api/groups/g%2F1/members/a%2F1/model-catalog", expect.objectContaining({
    method: "POST", redirect: "error", cache: "no-store", body: JSON.stringify(input),
  }));
});

it("keeps live suggestions local and restores built-ins after failure without changing the draft", async () => {
  const { catalogSession } = await import("./modelCatalog");
  const refresh = vi.fn().mockResolvedValueOnce(live).mockRejectedValueOnce(new Error("private"));
  const local = catalogSession(member, refresh, () => "first");
  applyAgentModelsPayload({ adapters: { "chatbot-custom": ["other-member"] } });
  const field = (options?: string[]) => render(<ModelField adapter={member.adapter} value="manual" onChange={noop} options={options} />);
  const success = await local.refresh();
  expect(success?.source).toBe("live");
  expect(field(success?.options)).toContain("fixture/model");
  expect(field(success?.options)).toContain('value="manual"');
  expect(field()).not.toContain("fixture/model");
  const failed = await local.refresh();
  expect(failed?.source).toBe("fallback");
  expect(field(failed?.options)).toContain('value="manual"');
  expect(field(failed?.options)).toContain("deepseek-chat");
  expect(field(failed?.options)).not.toMatch(/fixture\/model|private|other-member/);
  expect(modelSuggestions(member.adapter)).toEqual(["other-member"]);
  expect(refresh).toHaveBeenCalledTimes(2);
});

it("ignores stale responses and late errors on close, superseded request or account change", async () => {
  const { catalogSession } = await import("./modelCatalog");
  let token = "first";
  const refresh = vi.fn().mockResolvedValue(live);
  const session = catalogSession(member, refresh, () => token);
  const old = session.refresh();
  const newer = session.refresh();
  expect(await old).toBeNull();
  expect(await newer).toMatchObject({ source: "live", options: live.models });
  refresh.mockRejectedValueOnce(new Error("late"));
  const late = session.refresh();
  session.cancel();
  expect(await late).toBeNull();
  const prior = session.refresh();
  token = "second";
  expect(await prior).toBeNull();
  expect(await session.refresh()).toBeNull();
  expect(refresh).toHaveBeenCalledTimes(4);
});

it("rejects malformed, wrong-member or wrong-adapter catalogs without propagating response text", async () => {
  const { catalogSession } = await import("./modelCatalog");
  const invalid = [null, {}, { ...live, memberId: "peer" }, { ...live, adapter: "opencode" },
    { ...live, models: [] }, { ...live, source: "fallback" }, { ...live, source: "unknown" },
    { ...live, models: Array(501).fill("a") }, { ...live, models: ["--invalid"] },
    { ...live, models: ["my model"] }, { ...live, models: ["default"] },
    { ...live, models: ["abc\n"] }, { ...live, models: ["你".repeat(171)] }, { ...live, models: [3] }];
  const session = catalogSession(member, desktop.refreshMemberModelCatalog, () => null);
  for (const payload of [...invalid, fallback]) {
    invoke.mockResolvedValueOnce(payload);
    expect(await session.refresh()).toMatchObject({ source: "fallback" });
  }
  invoke.mockResolvedValueOnce({ ...live, models: ["one", "one", "two"] });
  expect(await session.refresh()).toEqual({ source: "live", options: ["one", "two"] });
  vi.stubGlobal("fetch", vi.fn(async () => new Response("private-provider-output", { status: 503 })));
  await expect(web.refreshMemberModelCatalog(member.groupId, member.id, input)).rejects.toThrow("未能读取模型候选。");
});
