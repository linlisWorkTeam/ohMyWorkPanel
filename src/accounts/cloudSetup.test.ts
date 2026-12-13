import { afterEach, describe, expect, it, vi } from "vitest";
import { cloudSetupRequired, claimCloudAdmin } from "./cloudSetup";

const code = "test-setup-code";
const password = " 一二三四五 ";
const response = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });
const login = vi.fn(async () => ({ token: "token", user_id: "seed-user-root", username: "root" }));

afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

describe("first cloud administrator", () => {
  it("does not reuse a previous setup state or treat malformed responses as an unclaimed server", async () => {
    const fetch = vi.fn()
      .mockResolvedValueOnce(response({ required: true }))
      .mockResolvedValueOnce(response({ required: false }))
      .mockResolvedValueOnce(response({ required: "false" }))
      .mockResolvedValueOnce(response({ required: true }, 503));
    vi.stubGlobal("fetch", fetch);
    await expect(cloudSetupRequired()).resolves.toBe(true);
    await expect(cloudSetupRequired()).resolves.toBe(false);
    expect(fetch).toHaveBeenCalledWith("/api/auth/setup", expect.objectContaining({ cache: "no-store" }));
    await expect(cloudSetupRequired()).rejects.toThrow();
    await expect(cloudSetupRequired()).rejects.toThrow();
  });

  it("validates the confirmation and UTF-8 length before any request", async () => {
    const fetch = vi.fn();
    vi.stubGlobal("fetch", fetch);
    for (const [proof, pass, confirmation] of [
      [" ", password, password], [code, password, password.trim()],
      [code, "一二三四五", "一二三四五"], [code, " ".repeat(16), " ".repeat(16)],
    ]) {
      await expect(claimCloudAdmin(proof, pass, confirmation, login)).rejects.toThrow();
    }
    expect(fetch).not.toHaveBeenCalled();
    expect(login).not.toHaveBeenCalled();
  });

  it("trims only the code, sends no confirmation and signs in as root once", async () => {
    const fetch = vi.fn().mockResolvedValue(response({ required: false }));
    vi.stubGlobal("fetch", fetch);
    const result = await claimCloudAdmin(" " + code + "\n", password, password, login);
    expect(fetch).toHaveBeenCalledWith("/api/auth/setup", expect.objectContaining({
      method: "POST", redirect: "error", body: JSON.stringify({ code, password }),
    }));
    expect(login).toHaveBeenCalledExactlyOnceWith("root", password);
    expect(result).toMatchObject({ auth: { username: "root" } });
  });

  it("returns to login after another operator wins, without trying the losing password", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(response(code, 409)));
    const result = await claimCloudAdmin(code, password, password, login);
    expect(result).toMatchObject({ message: expect.stringContaining("已") });
    expect(login).not.toHaveBeenCalled();
  });

  it("returns to login when setup succeeded but automatic login was interrupted", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(response({ required: false })));
    login.mockRejectedValueOnce(new Error(password));
    const result = await claimCloudAdmin(code, password, password, login);
    expect(result).toMatchObject({ message: expect.stringContaining("登录") });
    expect(JSON.stringify(result)).not.toContain(password);
  });

  it("does not sign in on missing or inconclusive confirmation", async () => {
    const fetch = vi.fn()
      .mockResolvedValueOnce(response({ required: true }))
      .mockResolvedValueOnce(new Response("unexpected"))
      .mockRejectedValueOnce(new Error(code));
    vi.stubGlobal("fetch", fetch);
    for (let attempt = 0; attempt < 3; attempt++) {
      await expect(claimCloudAdmin(code, password, password, login)).rejects.toThrow("设置结果");
    }
    expect(login).not.toHaveBeenCalled();
  });

  it.each([400, 403, 503])("does not expose response bodies or attempt login after HTTP %i", async status => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(response(code, status)));
    const result = claimCloudAdmin(code, password, password, login);
    await expect(result).rejects.toThrow();
    await expect(result).rejects.not.toThrow(code);
    expect(login).not.toHaveBeenCalled();
  });
});
