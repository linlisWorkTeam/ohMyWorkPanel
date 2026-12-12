import { afterEach, describe, expect, it, vi } from "vitest";
import { ruleInput, ruleProblem } from "./groupRules";

const eligible = new Set(["a", "b"]);
const base = { mode: "all", reviewerMemberId: "a" } as const;

describe("project rules", () => {
  it("retains order, strips inactive fields and excludes empty keyword lines", () => {
    expect(ruleInput("g", "自由文本", [
      { ...base, mode: "agent", agentMemberId: "a", keyword: "old" },
      { ...base, mode: "keyword", keyword: " hotfix ", agentMemberId: "b" },
      { ...base, keyword: "gone", agentMemberId: "b" },
    ], "  直接发布  \n\n清空目录\n")).toEqual({
      groupId: "g", announcement: "自由文本", conflictKeywords: ["直接发布", "清空目录"],
      reviewRules: [
        { ...base, mode: "agent", agentMemberId: "a" },
        { ...base, mode: "keyword", keyword: "hotfix" },
        base,
      ],
    });
  });

  it("detects invalid members and duplicate conditions independently of the reviewer", () => {
    const input = ruleInput("g", "", [base], "");
    expect(ruleProblem(input, eligible)).toBeNull();
    expect(ruleProblem(input, new Set(["b"]))).toContain("审查人");
    expect(ruleProblem({ ...input, reviewRules: [base, { ...base, reviewerMemberId: "b" }] }, eligible)).toContain("重复");
    expect(ruleProblem({ ...input, conflictKeywords: ["deploy", "DEPLOY"] }, eligible)).toContain("重复");
    expect(ruleProblem({ ...input, reviewRules: [{ ...base, mode: "agent" }] }, eligible)).toContain("执行者");
  });

  afterEach(() => vi.unstubAllGlobals());
  it("scopes the Web GET and POST to the selected group and sends no authority fields", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const input = ruleInput("g/1", "规则", [base], "直接发布");
    const rules = { ...input, canEdit: true, notice: "已备份" };
    const request = vi.fn(async () => Response.json(rules));
    vi.stubGlobal("fetch", request);
    const { api } = await import("../api-web");
    expect(await api.getGroupRules(input.groupId)).toEqual(rules);
    expect(await api.setGroupRules(input)).toEqual(rules);
    const path = "/api/groups/g%2F1/rules";
    expect(request).toHaveBeenNthCalledWith(1, path, expect.objectContaining({ method: "GET" }));
    expect(request).toHaveBeenNthCalledWith(2, path, expect.objectContaining({ method: "POST", body: JSON.stringify(input) }));
  });
});
