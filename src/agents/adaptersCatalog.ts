export type CliAdapterOption = { id: string; displayName: string; source?: string };

/** The executable catalog belongs to the bundled application, even when an older host advertises more. */
export const FALLBACK_CLI_ADAPTERS: CliAdapterOption[] = [
  { id: "mock", displayName: "模拟 Agent（离线演示）" },
  { id: "codex", displayName: "Codex CLI" },
  { id: "openclaw", displayName: "OpenClaw" },
  { id: "cursor", displayName: "Cursor CLI（agent/cursor-agent）" },
  { id: "claude-code", displayName: "Claude Code" },
  { id: "opencode", displayName: "OpenCode" },
  { id: "dsh", displayName: "DeepSeek Harness（dsh）" },
];

const supportedIds = new Set(FALLBACK_CLI_ADAPTERS.map(option => option.id));
export function isBuiltinAgent(adapter: string | null | undefined) {
  return supportedIds.has(adapter ?? "");
}

export function mergeCliAdapters(_remote: CliAdapterOption[] | null | undefined): CliAdapterOption[] {
  return FALLBACK_CLI_ADAPTERS.map(option => ({ ...option }));
}

export type AgentAdapterDraft = {
  adapter: string;
  executablePath: string;
  model: string | undefined;
};

export function buildAgentAdapterPayload(draft: AgentAdapterDraft) {
  if (!isBuiltinAgent(draft.adapter)) throw new Error("仅支持内置本地 Agent。");
  return {
    adapter: draft.adapter,
    executablePath: draft.executablePath,
    model: draft.model,
  };
}
