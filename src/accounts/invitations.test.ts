import { afterEach, describe, expect, it, vi } from "vitest";
import { inviteLifetime, joinInvitation, normalizeCode } from "./invitations";

const code = "ab12_CD-X";
const account = { token: "new-session", username: "member", user_id: "u" };
const body = (value: unknown) => new Response(JSON.stringify(value));
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("single-use invitations", () => {
  it("uses the entire code without converting case, shortening or accepting a URL", () => {
    expect(normalizeCode("  " + code + "\n")).toBe(code);
    for (const bad of ["", "  ", "../route", ".", "https://host/invite/abc", "abc?auth=x", "foo bar"]) {
      expect(normalizeCode(bad)).toBeNull();
    }
  });

  it("shows the old expiry only for legacy links", () => {
    expect(inviteLifetime(0)).toContain("长期有效");
    expect(inviteLifetime(1000)).toContain(new Date(1000).toLocaleString("zh-CN"));
    expect(inviteLifetime(1000)).not.toContain("长期有效");
  });

  it("registration consumes the invitation in one request", async () => {
    const fetch = vi.fn().mockResolvedValue(body(account));
    vi.stubGlobal("fetch", fetch);
    vi.stubGlobal("location", new URL("https://example.test"));
    const { api } = await import("../api-web");
    const auth = await joinInvitation(api, "register", code, " member ", "pw");
    expect(fetch).toHaveBeenCalledExactlyOnceWith("/api/auth/register", expect.objectContaining({
      method: "POST", body: JSON.stringify({ username: "member", password: "pw", inviteToken: code }),
    }));
    expect(auth).toEqual(account);
  });

  it("authorizes acceptance as the new user without replacing or clearing another session on failure", async () => {
    const fetch = vi.fn().mockResolvedValueOnce(body(account)).mockResolvedValueOnce(new Response("", { status: 401 }));
    vi.stubGlobal("fetch", fetch);
    vi.stubGlobal("location", new URL("https://example.test"));
    const { api, getAuthToken, onUnauthorized } = await import("../api-web");
    const logout = vi.fn();
    const remove = onUnauthorized(logout);
    const previous = getAuthToken();
    try {
      await expect(joinInvitation(api, "login", code, "member", "pw")).rejects.toThrow();
      expect(fetch).toHaveBeenNthCalledWith(2, "/api/invites/" + code + "/accept", expect.objectContaining({
        method: "POST", headers: expect.objectContaining({ Authorization: "Bearer new-session" }),
      }));
      expect(logout).not.toHaveBeenCalled();
      expect(getAuthToken()).toBe(previous);
    } finally { remove(); }
  });

  it("only posts the distinct revoke operation, even after an acceptance race", async () => {
    const fetch = vi.fn().mockResolvedValueOnce(new Response("", { status: 409 }));
    vi.stubGlobal("fetch", fetch);
    vi.stubGlobal("location", new URL("https://example.test"));
    const { api } = await import("../api-web");
    await expect(api.revokeInvite("group", "pending")).rejects.toThrow();
    expect(fetch).toHaveBeenCalledExactlyOnceWith("/api/groups/group/members/pending/revoke-invite", expect.objectContaining({ method: "POST" }));
    expect(fetch.mock.calls[0][1].body).toBeUndefined();
  });
});
