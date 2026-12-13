import { builtinModelsForAdapter } from "../agents/agentModels";
import type { Member } from "../types";
import { normalizedModel } from "./modelChoice";

type Input = { expectedAdapter: string };
type Catalog = { memberId: string; adapter: string; source: "live" | "fallback"; models: string[] };
type Refresh = (groupId: string, memberId: string, input: Input) => Promise<Catalog>;
export type Suggestions = { source: Catalog["source"]; options: string[] };

function checkedCatalog(result: Catalog, memberId: string, adapter: string): Catalog {
  const { source, models } = result;
  if (memberId !== result.memberId || adapter !== result.adapter || !Array.isArray(models) ||
      models.length > 500 || source !== (models.length ? "live" : "fallback")) {
    throw new Error("无效模型候选。");
  }
  const unique = new Set<string>();
  for (const value of models) {
    if (!normalizedModel(value) || /\s/u.test(value)) throw new Error("无效模型名称。");
    unique.add(value);
  }
  return { memberId, adapter, source, models: [...unique] };
}

export function modelCatalogClient(request: Refresh) {
  return {
    async refreshMemberModelCatalog(groupId: string, memberId: string, { expectedAdapter }: Input): Promise<Catalog> {
      try {
        const result = await request(groupId, memberId, { expectedAdapter });
        return checkedCatalog(result, memberId, expectedAdapter);
      } catch {
        // Do not expose provider responses, command output or transport details to the form.
        throw new Error("未能读取模型候选。");
      }
    },
  };
}

export function desktopModelCatalog(invoke: typeof import("@tauri-apps/api/core").invoke) {
  return modelCatalogClient((groupId, memberId, input) =>
    invoke<Catalog>("refresh_member_model_catalog", { groupId, memberId, input }));
}

// One short-lived request sequence per open editor. Never update the application's adapter catalog.
export function catalogSession(member: Member, query: Refresh, identity: () => string | null) {
  const auth = identity();
  const current = () => identity() === auth;
  let revision = 0;
  function cancel() { ++revision; }
  async function refresh(): Promise<Suggestions | null> {
    const { id, groupId, adapter } = member;
    if (!adapter || !current()) return null;
    const request = ++revision;
    const expired = () => request !== revision || !current();
    try {
      const result = await query(groupId, id, { expectedAdapter: adapter });
      if (expired()) return null;
      if (result.source === "live") return { source: "live", options: result.models };
    } catch {
      if (expired()) return null;
    }
    return { source: "fallback", options: builtinModelsForAdapter(adapter).filter(model => model !== "default") };
  }
  return { current, refresh, cancel };
}
