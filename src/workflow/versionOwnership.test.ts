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
  it("selects a version with both IDs scoped and encoded", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const request = vi.fn(async () => Response.json(versions[1]));
    vi.stubGlobal("fetch", request);
    const { api } = await import("../api-web");
    expect(await api.selectCurrentVersion("g/1", "v#2")).toEqual(versions[1]);
    expect(request).toHaveBeenCalledWith("/api/groups/g%2F1/versions/v%232/select", expect.objectContaining({ method: "POST" }));
  });
});
