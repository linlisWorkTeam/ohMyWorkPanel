import { afterEach, describe, expect, it, vi } from "vitest";
import type { Member, ProjectVersion, VersionBoard } from "../types";
import { currentVersion, versionActor, versionSendError } from "./versionOwnership";

describe("version ownership", () => {
  const v = (id: string, status = "planning") => ({ id, status, groupId: "team" } as ProjectVersion);
  const versions = [v("latest"), v("current"), v("released", "released")];
  const board = { versions, activeVersionId: "current", conflictVersionIds: [] } as unknown as VersionBoard;

  it("only accepts the designated active version of this project", () => {
    expect(currentVersion(board, "team")).toBe(versions[1]);
    expect(currentVersion(board, "other")).toBeNull();
    expect(currentVersion({ ...board, activeVersionId: "released" }, "team")).toBeNull();
    expect(currentVersion({ ...board, activeVersionId: null }, "team")).toBeNull();
    expect(currentVersion({ ...board, activeVersionId: undefined }, "team")).toBeNull();
    expect(currentVersion({ ...board, conflictVersionIds: ["latest", "current"] }, "team")).toBeNull();
  });

  it("only dispatches from the caller's own active human membership", () => {
    const people = [
      { id: "owner", kind: "user", isActive: true, authUserId: "creator" },
      { id: "left", kind: "user", isActive: false, authUserId: "admin" },
      { id: "robot", kind: "agent", isActive: true, authUserId: "admin" },
      { id: "viewer", kind: "user", isActive: true, authUserId: "member" },
    ] as Member[];
    expect(versionActor(people, undefined)).toBeNull();
    expect(versionActor(people, "admin")).toBeNull();
    expect(versionActor(people, "member")).toBe("viewer");
  });

  it("distinguishes a missing current version from unrelated send failures", () => {
    expect(versionSendError("当前项目存在多个未发布版本")).toContain("选择");
    expect(versionSendError(new Error("当前项目没有活动版本"))).toContain("创建");
    expect(versionSendError("访问被拒绝")).toBeNull();
  });

  afterEach(() => vi.unstubAllGlobals());
  it("posts the original Git preview for confirmation, explicit null to unlink and only IDs to adopt", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const preview = { kind: "branch", value: "release/v1", sha: "a".repeat(64), previewId: "nonce" } as const;
    const request = vi.fn().mockResolvedValueOnce(Response.json(preview));
    request.mockImplementation(() => Promise.resolve(Response.json(versions[1])));
    vi.stubGlobal("fetch", request);
    const { api } = await import("../api-web");
    const verified = await api.previewVersionGit("v#2", preview.kind, preview.value);
    expect(verified).toEqual(preview);
    await api.setVersionGit("v#2", verified);
    await api.setVersionGit("v#2", null);
    await api.acceptVersionSuggestion("g/1", "r#3");
    const git = "/api/project-versions/v%232/git";
    expect(request.mock.calls.map(([path, options]) => [path, options.method, options.body && JSON.parse(options.body)])).toEqual([
      [git + "/preview", "POST", { kind: preview.kind, value: preview.value }],
      [git, "POST", { binding: preview }],
      [git, "POST", { binding: null }],
      ["/api/groups/g%2F1/version-suggestions/r%233/accept", "POST", undefined],
    ]);
  });

  it("submits only the reviewed draft ID with the edited Web roadmap, without approving or starting", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const request = vi.fn(async () => Response.json(versions[1]));
    vi.stubGlobal("fetch", request);
    const { api } = await import("../api-web");
    const edited = { what: "用户审阅", reviewedDraftRunId: "draft-1", requesterMemberId: "owner" };
    await api.updateVersionRoadmap("current", edited);
    expect(request).toHaveBeenCalledExactlyOnceWith("/api/project-versions/current/roadmap",
      expect.objectContaining({ method: "PUT", body: JSON.stringify(edited) }));
  });

  it("selects a version with both IDs scoped and encoded", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const request = vi.fn(async () => Response.json(versions[1]));
    vi.stubGlobal("fetch", request);
    const { api } = await import("../api-web");
    expect(await api.selectCurrentVersion("g/1", "v#2")).toEqual(versions[1]);
    expect(request).toHaveBeenCalledWith("/api/groups/g%2F1/versions/v%232/select", expect.objectContaining({ method: "POST" }));
  });
});
