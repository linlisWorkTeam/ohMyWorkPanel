import { afterEach, describe, expect, it, vi } from "vitest";

describe("private waiting requests", () => {
  it("keeps each account's local draft separate and removes only its own saved copy", async () => {
    const { composerDraftKey, clearComposerDraft } = await import("../hooks/useComposerDraft");
    const storage = { removeItem: vi.fn() };
    vi.stubGlobal("localStorage", storage);
    const owner = composerDraftKey("team", true, "creator");
    expect(owner).not.toBe(composerDraftKey("team", true, "viewer"));
    expect(owner).not.toBe(composerDraftKey("other", true, "creator"));
    expect(composerDraftKey("team", true, undefined)).toBeUndefined();
    expect(composerDraftKey("team", false, undefined)).toBe("team");
    clearComposerDraft(owner);
    expect(storage.removeItem).toHaveBeenCalledExactlyOnceWith("lp.composer." + owner);
  });

  afterEach(() => vi.unstubAllGlobals());

  it("saves the original content and ordered mentions, then uses just an ID and confirmed version", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const send = vi.fn(async (_path: string, _options: RequestInit) => Response.json(null));
    vi.stubGlobal("fetch", send);
    const { api } = await import("../api-web");
    const input = { senderMemberId: "me", content: "[引用消息 reply]\n@B @A  开始", mentionMemberIds: ["B", "A"] };
    await api.listWaitingRequests("g/1");
    await api.saveWaitingRequest("g/1", input);
    await api.sendWaitingRequest("g/1", "id#2", "version-3");
    await api.removeWaitingRequest("g/1", "id#2");
    const endpoint = "/api/groups/g%2F1/waiting-requests";
    expect(send.mock.calls.map(([url, options]) => [url, options.method ?? "GET", options.body && JSON.parse(String(options.body))])).toEqual([
      [endpoint, "GET", undefined],
      [endpoint, "POST", input],
      [endpoint + "/id%232/send", "POST", { versionId: "version-3" }],
      [endpoint + "/id%232", "DELETE", undefined],
    ]);
  });
});
