import { describe, expect, it } from "vitest";
import { buildAgentAdapterPayload, FALLBACK_CLI_ADAPTERS, mergeCliAdapters } from "./adaptersCatalog";

const ids = ["mock", "codex", "openclaw", "cursor", "claude-code", "opencode", "dsh"];
const oldRemote = {
  adapter: "connecter-remote", executablePath: "codex", model: "test",
  connecterBaseUrl: "https://example.invalid", connecterEnv: "canary",
  connecterGroupRef: "test", connecterTargetSubjectId: "old", connecterBearer: "test-only",
};

describe("built-in member adapters", () => {
  it("keeps the same local options with an old, empty or malicious server catalog", () => {
    expect(FALLBACK_CLI_ADAPTERS.map(a => a.id)).toEqual(ids);
    const injected = ["connecter-remote", "custom", "acme-cli", "codex", "codex", "Mock", "__proto__"]
      .map(id => ({ id, displayName: "External label", source: "manifest", executable: "external" }));
    for (const rows of [null, undefined, [], injected]) {
      const result = mergeCliAdapters(rows);
      expect(result).toEqual(FALLBACK_CLI_ADAPTERS);
      expect(result.find(a => a.id === "codex")).toEqual({ id: "codex", displayName: "Codex CLI" });
    }
  });

  it("refuses unsupported drafts and emits only local fields for known adapters", () => {
    for (const adapter of [oldRemote.adapter, "custom", "acme-cli", "Codex", "", "__proto__"]) {
      expect(() => buildAgentAdapterPayload({ ...oldRemote, adapter })).toThrow();
    }
    for (const adapter of ids) {
      expect(buildAgentAdapterPayload({ ...oldRemote, adapter })).toEqual({ adapter, executablePath: "codex", model: "test" });
    }
  });
});
