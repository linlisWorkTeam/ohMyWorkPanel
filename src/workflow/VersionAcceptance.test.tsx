import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Acceptance, ProjectVersion } from "../types";
import { VersionAcceptance } from "./VersionAcceptance";

const evidence = { files: [], tests: [], artifacts: [], diffs: 0 };
const record: Acceptance = {
  versionId: "v", reportId: "report", status: "pending", adminMemberId: "a", runId: "run",
  reason: "预验收通过", issues: [], risks: ["<script>risk</script>"],
  report: {
    fingerprint: "internal", roadmap: { name: "v1", what: "", who: "", how: "", oneLiner: "" },
    waves: [], requirements: 0, completed: 0, runs: 1, elapsedMs: null, missingElapsed: 1,
    tokens: 31, missingTokens: 0, adapter: evidence, reported: evidence, problems: [], truncated: false,
  },
};

describe("version acceptance", () => {
  const render = (status: string, entry?: Acceptance, sender: string | null = "owner", complete = true) =>
    renderToStaticMarkup(<VersionAcceptance version={{ id: "v", status } as ProjectVersion} record={entry}
      members={[]} canManage senderMemberId={sender} busy={false} dirty={false} complete={complete} run={async () => {}} />);

  it("gates all human decisions by identity and a current report, escaping supplied risks", () => {
    const pending = render("awaiting_acceptance", record);
    expect(pending).toContain("通过终验");
    expect(pending).toContain("&lt;script&gt;risk&lt;/script&gt;");
    expect(pending).toContain("已知 Token 31");
    expect(pending).not.toContain("标记已发布");
    expect(render("awaiting_acceptance", record, null)).not.toContain("<button");
    expect(render("awaiting_acceptance", { ...record, reportId: "" })).not.toContain("<button");
    expect(render("awaiting_release", record)).not.toContain("<button");
  });

  it("never publishes from status alone or approves a version with unfinished Waves", () => {
    expect(render("awaiting_release")).toContain("发起预验收");
    expect(render("awaiting_release", undefined, "owner", false)).not.toContain("<button");
    const approved = { ...record, status: "approved" as const, decidedBy: "owner" };
    expect(render("awaiting_release", approved)).toContain("标记已发布");
    expect(render("awaiting_release", { ...approved, decidedBy: null })).not.toContain("标记已发布");
    expect(render("awaiting_release", { ...approved, status: "stale" })).toContain("重新预验收");
    expect(render("released", approved)).not.toContain("<button");
    expect(render("released")).toBe("");
  });

  afterEach(() => vi.unstubAllGlobals());

  it("posts the displayed report identifier and sender in one scoped Web call", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const request = vi.fn(async () => Response.json(record));
    vi.stubGlobal("fetch", request);
    const { api } = await import("../api-web");
    const input = { action: "reject", senderMemberId: "owner", reportId: "report", reason: "缺少核验" } as const;
    await api.decideVersionAcceptance("v/1", input);
    expect(request).toHaveBeenCalledExactlyOnceWith("/api/project-versions/v%2F1/acceptance",
      expect.objectContaining({ method: "POST", body: JSON.stringify(input) }));
  });
});
