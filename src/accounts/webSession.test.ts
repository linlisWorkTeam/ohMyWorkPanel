import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const key = "ohmyworkpanel_auth_token";
const userKey = "ohmyworkpanel_auth_user";
const previous = "old-login";
const current = "new-login";

class Socket {
  static all: Socket[] = [];
  static OPEN = 1;
  static CONNECTING = 0;
  readyState = Socket.OPEN;
  onopen?: () => void;
  onclose?: (event: { code: number }) => void;
  onmessage?: (event: { data: string }) => void;
  constructor(public url: string) { Socket.all.push(this); }
  close = vi.fn(() => { this.readyState = 3; });
  send = vi.fn();
  drop(code: number) {
    this.readyState = 3;
    this.onclose?.({ code });
  }
}

async function setup() {
  const web = await import("../api-web");
  const ws = await import("../stubs/tauri-event");
  const logout = vi.fn();
  const received = vi.fn();
  web.onUnauthorized(logout);
  const stop = await ws.listen("chat-event", received);
  const first = Socket.all[0];
  first.onopen?.();
  received.mockClear();
  return { web, logout, received, first, stop };
}

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
  Socket.all.length = 0;
  const values = new Map([[key, previous], [userKey, "previous user"]]);
  vi.stubGlobal("localStorage", {
    getItem: (k: string) => values.get(k) ?? null,
    setItem: (k: string, v: string) => values.set(k, v),
    removeItem: (k: string) => values.delete(k),
  });
  vi.stubGlobal("location", new URL("https://example.test"));
  vi.stubGlobal("window", new EventTarget());
  vi.stubGlobal("document", Object.assign(new EventTarget(), { visibilityState: "visible" }));
  vi.stubGlobal("WebSocket", Socket);
  vi.stubGlobal("fetch", vi.fn(async () => new Response("", { status: 401 })));
});
afterEach(() => {
  vi.clearAllTimers();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("web session lifetime", () => {
  it("ends a revoked socket once, with no anonymous reconnection on focus or timer", async () => {
    const { web, first, logout, received } = await setup();
    first.drop(4001);
    first.drop(4001);
    first.onmessage?.({ data: '{"kind":"old"}' });
    document.dispatchEvent(new Event("visibilitychange"));
    vi.advanceTimersByTime(65000);
    expect(logout).toHaveBeenCalledTimes(1);
    expect(web.getAuthToken()).toBeNull();
    expect(localStorage.getItem(key)).toBeNull();
    expect(localStorage.getItem(userKey)).toBeNull();
    expect(Socket.all).toHaveLength(1);
    expect(received).not.toHaveBeenCalled();
    expect(fetch).not.toHaveBeenCalled();
  });

  it("preserves reconnects for an interrupted network until a current 401", async () => {
    const { web, first, logout } = await setup();
    first.drop(1006);
    vi.advanceTimersByTime(1001);
    expect(Socket.all).toHaveLength(2);
    expect(Socket.all[1].url).toBe(first.url);
    await expect(web.api.verify()).rejects.toThrow();
    expect(logout).toHaveBeenCalledOnce();
    expect(Socket.all[1].close).toHaveBeenCalled();
    expect(web.getAuthToken()).toBeNull();
    vi.advanceTimersByTime(65000);
    expect(Socket.all).toHaveLength(2);
  });

  it("ignores late 401, frames and close from the previous session", async () => {
    const { web, first, logout, received } = await setup();
    const delayed = web.api.verify();
    web.setAuthToken(current);
    await expect(delayed).rejects.toThrow();
    first.onmessage?.({ data: '{"kind":"old"}' });
    first.drop(4001);
    expect(web.getAuthToken()).toBe(current);
    expect(localStorage.getItem(key)).toBe(current);
    expect(logout).not.toHaveBeenCalled();
    expect(received).not.toHaveBeenCalled();
    expect(Socket.all.at(-1)?.url).toContain(current);
  });

  it("does not publish the old account's successful response after replacement", async () => {
    const { web } = await setup();
    vi.stubGlobal("fetch", async () => Response.json({ sub: "old user" }));
    const delayed = web.api.verify();
    web.setAuthToken(current);
    await expect(delayed).rejects.toThrow();
  });

  it("leaves the existing session intact on login, registration and provisional invitation failures", async () => {
    const { web, logout } = await setup();
    await expect(web.api.login("user", "wrong")).rejects.toThrow();
    await expect(web.api.register("user", "wrong", "invalid")).rejects.toThrow();
    await expect(web.api.acceptInvite("other", "provisional")).rejects.toThrow();
    expect(logout).not.toHaveBeenCalled();
    expect(web.getAuthToken()).toBe(previous);
  });

  it("clears the old tab but preserves the replacement identity stored in a different tab", async () => {
    const { web, logout, first } = await setup();
    const signal = () => window.dispatchEvent(Object.assign(new Event("storage"), { key, newValue: localStorage.getItem(key) }));
    signal();
    expect(logout).not.toHaveBeenCalled();
    localStorage.setItem(key, current);
    localStorage.setItem(userKey, "new user");
    signal();
    expect(logout).toHaveBeenCalledOnce();
    expect(web.getAuthToken()).toBeNull();
    first.drop(4001);
    document.dispatchEvent(new Event("visibilitychange"));
    expect(Socket.all).toHaveLength(1);
    expect(localStorage.getItem(key)).toBe(current);
    expect(localStorage.getItem(userKey)).toBe("new user");
  });

  it("preserves another tab's login if a 401 arrives before the storage event", async () => {
    const { web, logout } = await setup();
    const delayed = web.api.verify();
    localStorage.setItem(key, current);
    localStorage.setItem(userKey, "new user");
    await expect(delayed).rejects.toThrow();
    expect(logout).toHaveBeenCalledOnce();
    expect(localStorage.getItem(key)).toBe(current);
    expect(localStorage.getItem(userKey)).toBe("new user");
  });

  it("drops a late verify response before it can persist a replaced user's identity", async () => {
    const { web, logout } = await setup();
    vi.stubGlobal("fetch", async () => Response.json({ sub: "old user" }));
    const delayed = web.api.verify();
    localStorage.setItem(key, current);
    localStorage.setItem(userKey, "new user");
    await expect(delayed).rejects.toThrow();
    expect(logout).toHaveBeenCalledOnce();
    expect(localStorage.getItem(userKey)).toBe("new user");
  });

  it("checks the account when the browser restores a page from cache", async () => {
    const { web, logout } = await setup();
    localStorage.removeItem(key);
    window.dispatchEvent(new Event("pageshow"));
    expect(web.getAuthToken()).toBeNull();
    expect(logout).toHaveBeenCalledOnce();
  });

  it("cancels a pending reconnect on logout even if another tab signs in", async () => {
    const { web, first } = await setup();
    first.drop(1006);
    web.setAuthToken(null);
    localStorage.setItem(key, current);
    vi.advanceTimersByTime(65000);
    expect(Socket.all).toHaveLength(1);
    expect(fetch).not.toHaveBeenCalled();
  });
});
