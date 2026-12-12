import { afterEach, describe, expect, it, vi } from "vitest";
import { isSameEvaluation, normalizeBotDraft, validateBotDraft, verifyOhMyBotProbe } from "./ohMyBotChannel";

const expected = {
  botId: "instance-bot", actorId: "owner", groupId: "fixture-a", requestId: "request-a",
  displayName: "灯灯", createdAt: 7, message: "测试回执",
};

afterEach(() => {
  vi.resetModules();
  vi.unstubAllGlobals();
});

describe("ohMyBot settings and probe", () => {
  it("validates Unicode code points, not UTF-16 code units", () => {
    const draft = normalizeBotDraft({ displayName: " 灯灯 ", avatar: " 💡💡💡💡💡💡💡💡 ", persona: "" });
    expect(draft.displayName).toBe("灯灯");
    expect(validateBotDraft(draft)).toBeNull();
    expect(validateBotDraft({ ...draft, avatar: draft.avatar + "💡" })).toMatch(/头像/);
    expect(validateBotDraft({ ...draft, displayName: "" })).toMatch(/显示名称/);
    expect(validateBotDraft({ ...draft, persona: "说明".repeat(501) })).toMatch(/角色说明/);
  });

  it("requires POST and authenticated readback against the same group and request", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "localhost" });
    vi.stubGlobal("localStorage", { getItem: () => "fixture-jwt" });
    const fetch = vi.fn<typeof globalThis.fetch>();
    vi.stubGlobal("fetch", fetch);
    const profile = { ...expected, avatar: "灯", persona: "协调", groups: [
      { id: "fixture-a", name: "群 A" }, { id: "fixture-b", name: "群 B" },
    ] };
    fetch.mockResolvedValueOnce(Response.json(profile));
    const { api } = await import("../api-web");
    const loaded = await api.getOhMyBot();
    expect(loaded?.groups).toEqual(profile.groups);
    const second = { ...expected, groupId: "fixture-b", requestId: "request-b" };
    for (const receipt of [expected, second]) {
      fetch.mockResolvedValueOnce(Response.json(receipt)).mockResolvedValueOnce(Response.json(receipt));
      await expect(verifyOhMyBotProbe(api, loaded!, receipt.groupId, receipt.requestId)).resolves.toEqual(receipt);
      expect(fetch).toHaveBeenCalledWith(`/api/ohmybot/groups/${receipt.groupId}/probe`, expect.objectContaining({
        method: "POST", body: JSON.stringify({ requestId: receipt.requestId }),
        headers: expect.objectContaining({ Authorization: "Bearer fixture-jwt" }),
      }));
      expect(fetch).toHaveBeenCalledWith(`/api/ohmybot/groups/${receipt.groupId}/receipts/${receipt.requestId}`,
        expect.objectContaining({ headers: expect.objectContaining({ Authorization: "Bearer fixture-jwt" }) }));
    }
    expect(fetch).toHaveBeenCalledTimes(5);
  });

  it("does not show success if the readback differs, or if both results use a different actor", async () => {
    const post = vi.fn().mockResolvedValue(expected);
    const read = vi.fn().mockResolvedValue({ ...expected, message: "非原始回执" });
    const transport = { sendOhMyBotProbe: post, readOhMyBotReceipt: read };
    await expect(verifyOhMyBotProbe(transport, expected, expected.groupId, expected.requestId)).rejects.toThrow(/不一致/);
    const wrong = { ...expected, actorId: "different" };
    post.mockResolvedValue(wrong);
    read.mockResolvedValue(wrong);
    await expect(verifyOhMyBotProbe(transport, expected, expected.groupId, expected.requestId)).rejects.toThrow(/不一致/);
  });

  it("separates explicit creation, fixture dispatch and read-only progress", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "localhost" });
    vi.stubGlobal("localStorage", { getItem: () => "fixture-jwt" });
    const fetch = vi.fn<typeof globalThis.fetch>();
    vi.stubGlobal("fetch", fetch);
    const { api } = await import("../api-web");
    const created = { ...expected, groupName: "隔离群", agentId: "fixture-agent", requestId: "create-id" };
    const queued = { ...expected, agentId: created.agentId, runId: "lab-run", status: "queued" as const,
      requestId: "eval-id", output: null, error: null };
    const completed = { ...queued, status: "completed" as const, output: "fixture pass" };
    fetch.mockResolvedValueOnce(Response.json(created));
    await expect(api.createOhMyBotGroup(created.groupName, created.requestId)).resolves.toEqual(created);
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(fetch).toHaveBeenLastCalledWith("/api/ohmybot/groups", expect.objectContaining({
      method: "POST", body: JSON.stringify({ requestId: "create-id", name: "隔离群" }),
    }));

    fetch.mockResolvedValueOnce(Response.json(queued));
    const started = await api.startOhMyBotEvaluation(created.groupId, queued.requestId);
    expect(fetch).toHaveBeenLastCalledWith("/api/ohmybot/groups/fixture-a/evaluations", expect.objectContaining({
      method: "POST", body: JSON.stringify({ requestId: "eval-id", fixture: "pass" }),
    }));

    fetch.mockResolvedValueOnce(Response.json(completed));
    const readback = await api.readOhMyBotEvaluation(started.groupId, started.requestId);
    expect(readback).toEqual(completed);
    expect(isSameEvaluation(started, readback)).toBe(true);
    expect(isSameEvaluation(started, { ...readback, runId: "different" })).toBe(false);
    expect(isSameEvaluation(started, { ...readback, groupId: "fixture-b" })).toBe(false);
    expect(fetch).toHaveBeenLastCalledWith("/api/ohmybot/groups/fixture-a/receipts/eval-id", {
      headers: { "Content-Type": "application/json", Authorization: "Bearer fixture-jwt" },
    });
    expect(fetch).toHaveBeenCalledTimes(3);
  });

  it("hides the optional settings for denied or older-server responses", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "localhost" });
    const fetch = vi.fn<typeof globalThis.fetch>();
    vi.stubGlobal("fetch", fetch);
    const { api } = await import("../api-web");
    fetch.mockResolvedValueOnce(new Response("Forbidden", { status: 403 }))
      .mockResolvedValueOnce(new Response("Not Found", { status: 404 }))
      .mockResolvedValueOnce(new Response("<html>SPA fallback</html>", { headers: { "Content-Type": "text/html" } }));
    for (let i = 0; i < 3; i++) await expect(api.getOhMyBot()).resolves.toBeNull();
  });
});
