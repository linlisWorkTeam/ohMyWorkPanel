import { readFileSync } from "node:fs";
import { afterEach, expect, it, vi } from "vitest";
import { api as desktop } from "../api";
import { api as alternate } from "../api-tauri";
import { api as web } from "../api-web";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
afterEach(() => { invoke.mockReset(); vi.unstubAllGlobals(); });

const base = { groupId: "g", displayName: "成员", roleDescription: "" };
const agent = { ...base, kind: "agent" as const, adapter: "codex", executablePath: "codex" };
const legacy = { ...agent, adapter: "connecter-remote", connecterBaseUrl: "https://example.invalid",
  connecterEnv: "canary", connecterGroupRef: "old", connecterTargetSubjectId: "old", connecterBearer: "test-only" };

it("renders no remote setup or credential fields and retains the local and API-key forms", () => {
  for (const file of ["src/App.tsx", "src/design/PreviewWorkbench.tsx"]) {
    const source = readFileSync(file, "utf8");
    expect(source).not.toMatch(/connecter|Directory groupRef|远程 Agent/i);
  }
  const app = readFileSync("src/App.tsx", "utf8");
  for (const field of ["buildAgentAdapterPayload({", "newMember.executablePath", "newMember.apiKey",
    "chatbotAdapterFor(newMember.chatbotProvider)", "newMember.apiUrl.trim()"]) expect(app).toContain(field);
});

it("blocks unsupported and mixed legacy submissions before HTTP or either IPC wrapper", async () => {
  invoke.mockResolvedValue({});
  const fetch = vi.fn(async () => Response.json({}));
  vi.stubGlobal("fetch", fetch);
  for (const api of [desktop, alternate, web]) {
    for (const draft of [legacy, { ...legacy, adapter: "codex" }, { ...agent, adapter: "custom" },
      { ...agent, adapter: "third-party" }, { ...legacy, kind: "chatbot" as const }]) {
      await expect(api.addMember(draft)).rejects.toThrow();
    }
  }
  expect(invoke).not.toHaveBeenCalled();
  expect(fetch).not.toHaveBeenCalled();
});

it("continues to send built-in CLI, ChatBot and invite payloads without changing the command", async () => {
  const fetch = vi.fn().mockImplementation(async () => Response.json({}));
  vi.stubGlobal("fetch", fetch);
  const bot = { ...base, kind: "chatbot" as const, chatbotProvider: "custom" as const,
    apiUrl: "https://example.invalid/v1", apiKey: "test-only" };
  const invite = { ...base, kind: "user" as const, invite: true };
  for (const input of [agent, bot, invite]) {
    await desktop.addMember(input);
    await alternate.addMember(input);
    const webInput = input.kind === "agent" ? { ...base, kind: input.kind, adapter: input.adapter } : input;
    await web.addMember(webInput);
    expect(invoke).toHaveBeenLastCalledWith("add_member", { input });
    expect(fetch.mock.calls.at(-1)?.[0]).toBe("/api/groups/g/members");
    expect(JSON.parse(fetch.mock.calls.at(-1)?.[1].body)).toEqual(webInput);
  }
  expect(invoke).toHaveBeenCalledTimes(6);
});

it("does not expose manifests through the Web adapter API", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => Response.json([
    { id: "codex", displayName: "External", source: "manifest" },
    { id: "connecter-remote", displayName: "Legacy" },
    { id: "custom", displayName: "Other" },
  ])));
  const catalog = await web.listCliAdapters();
  expect(catalog.find(option => option.id === "codex")).toEqual({ id: "codex", displayName: "Codex CLI" });
  expect(catalog.some(option => ["connecter-remote", "custom"].includes(option.id))).toBe(false);
});

it("keeps a selected executable local to the desktop and does not forward blank paths on Web", async () => {
  const fetch = vi.fn().mockImplementation(async () => Response.json({}));
  vi.stubGlobal("fetch", fetch);
  await expect(web.addMember(agent)).rejects.toThrow();
  expect(fetch).not.toHaveBeenCalled();
  await web.addMember({ ...agent, executablePath: "" });
  expect(JSON.parse(fetch.mock.calls.at(-1)?.[1].body)).not.toHaveProperty("executablePath");
  const app = readFileSync("src/App.tsx", "utf8");
  expect(app).toContain('!requiresAuth && newMember.adapter !== "mock"');
  expect(app).toContain("需与所选工具匹配");
});
