import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Acceptance, GitReleaseReceipt, ProjectVersion } from "../types";
import { VersionAcceptance } from "./VersionAcceptance";

const binding = { kind: "branch", value: "stable", sha: "1".repeat(40) } as const;
const receipt: GitReleaseReceipt = {
  versionId: "v", status: "pending", branch: binding.value, mode: "commit", commit: "b".repeat(40), reason: "待核实",
};
const evidence = { files: [], tests: [], artifacts: [], diffs: 0 };
const record: Acceptance = {
  versionId: "v", reportId: "r", status: "approved", decidedBy: "owner", issues: [], risks: [],
  adminMemberId: "a", runId: "r", reason: "",
  report: {
    fingerprint: "fp", roadmap: { name: "v1", oneLiner: "", what: "", who: "", how: "" }, waves: [], problems: [],
    requirements: 1, completed: 1, runs: 1, elapsedMs: 0, missingElapsed: 0, tokens: null, missingTokens: 1,
    adapter: evidence, reported: evidence, truncated: false,
  },
};
const render = (props: Partial<Parameters<typeof VersionAcceptance>[0]>) =>
  renderToStaticMarkup(<VersionAcceptance version={{ id: "v", status: "awaiting_release" } as ProjectVersion}
    canManage record={record} members={[]} senderMemberId="owner" complete busy={false} dirty={false}
    binding={binding} run={async () => {}} {...props} />);

describe("Git release", () => {
  it("requires an approved bound version, management rights and a preview even for panel-only release", () => {
    const approved = render({});
    expect(approved).not.toContain("标记已发布");
    expect(approved).toContain("预览发布");
    expect(approved).not.toContain("确认提交并发布");
    expect(approved).not.toContain("确认仅记录发布");
    expect(render({ canManage: false })).not.toContain("预览发布");
    expect(render({ complete: false })).not.toContain("预览发布");
    expect(render({ record: { ...record, status: "stale" } })).not.toContain("预览发布");
    expect(render({ binding: undefined })).toContain("标记已发布");
  });

  it("never presents the target SHA as evidence until release, and only offers recovery while pending", () => {
    const pending = render({ receipt });
    expect(pending).toContain("核对提交");
    expect(pending).not.toContain("预览发布");
    expect(pending).not.toContain(receipt.commit);
    expect(render({ receipt, canManage: false })).not.toContain("核对提交");
    const stale = render({ receipt, record: { ...record, status: "stale" } });
    expect(stale).toContain("核对提交");
    expect(stale).toContain("重新预验收");
    expect(stale).not.toContain("预览发布");
    expect(render({ receipt: { ...receipt, versionId: "other" } })).not.toContain("核对提交");
    const failed = render({ receipt: { ...receipt, status: "failed", reason: "<失败>" } });
    expect(failed).toContain("&lt;失败&gt;");
    expect(failed).toContain("预览发布");
    expect(failed).not.toContain(receipt.commit);
    const released = render({ receipt: { ...receipt, status: "released" },
      version: { id: "v", status: "released" } as ProjectVersion, canManage: false });
    expect(released).toContain(receipt.commit);
    expect(released).not.toContain("核对提交");
  });

  it("makes a full snapshot opt-in and distinguishes pending and failed references from released commits", () => {
    const options = render({});
    expect(options).toContain("整个工作区快照");
    expect(options).not.toContain("确认快照并发布");
    const snapshotRef = "refs/ohmyworkpanel/releases/" + "6".repeat(64);
    const snapshot = { ...receipt, mode: "workspace" as const, snapshotRef };
    const pending = render({ receipt: snapshot });
    expect(pending).toContain(snapshotRef);
    expect(pending).toContain("核对提交");
    expect(pending).not.toContain(receipt.commit);
    const failed = render({ receipt: { ...snapshot, status: "failed" } });
    expect(failed).toContain("失败");
    expect(failed).not.toContain(receipt.commit);
    const released = render({ version: { id: "v", status: "released" } as ProjectVersion, canManage: false,
      receipt: { ...snapshot, status: "released" } });
    expect(released).toContain("已发布 · 整个工作区快照");
    expect(released).toContain(snapshotRef);
    expect(released).toContain(receipt.commit);
    expect(released).not.toContain("预览发布");
  });

  afterEach(() => vi.unstubAllGlobals());

  it("sends only mode, preview ID or an empty recovery request to the scoped Web route", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const request = vi.fn(async () => Response.json({}));
    vi.stubGlobal("fetch", request);
    const { api } = await import("../api-web");
    await api.previewGitRelease("v/1", "workspace");
    await api.previewGitRelease("v/1", "panel");
    await api.confirmGitRelease("v/1", "preview");
    await api.recoverGitRelease("v/1");
    expect(request).toHaveBeenCalledTimes(4);
    const calls = [["preview", { mode: "workspace" }], ["preview", { mode: "panel" }], ["confirm", { previewId: "preview" }], ["recover", {}]] as const;
    calls.forEach(([step, input], i) => {
      expect(request).toHaveBeenNthCalledWith(i + 1, "/api/project-versions/v%2F1/git-release/" + step,
        expect.objectContaining({ method: "POST", body: JSON.stringify(input) }));
    });
  });
});
