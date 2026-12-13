import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { TaskRun } from "../types";
import { RunResult } from "../chat/RunResult";
import { CliSessionHint, CliWorkspaceHint } from "./CliSession";

function output(value?: unknown, detail = false) {
  const run: TaskRun = {
    id: "run", groupId: "project", rootMessageId: "request", agentMemberId: "agent", status: "completed",
    parentRunId: null, depth: 0, outputMessageId: "reply", reviewStatus: null, reviewerMemberId: null,
    errorMessage: null, createdAt: 1, startedAt: 1, completedAt: 2,
  };
  Object.assign(run, { cliSession: value, cliSessionId: "private-handle" });
  return renderToStaticMarkup(<RunResult run={run} scope={{ runs: [run] }} detail={detail} />);
}

describe("CLI session projections", () => {
  it("distinguishes new, resumed and safely rebuilt sessions without leaking the handle", () => {
    for (const [state, label] of [["new", "已新建"], ["resumed", "已复用"], ["rebuilt", "失效后已重建"],
      ["isolated", "独立执行"], ["unavailable", "无法复用"]]) {
      for (const detail of [false, true]) {
        const html = output(state, detail);
        expect(html).toContain(label);
        expect(html).not.toContain("private-handle");
      }
    }
    expect(output("unavailable")).toContain("未取得");
    expect(output("isolated", true)).toContain("不覆盖普通会话");
    expect(output("resumed", true)).toContain("同一版本");
  });

  it("does not infer any state from a legacy handle, unrecognized field or raw id", () => {
    for (const value of [undefined, null, "private-handle", "constructor", "toString", { id: "private-handle" }, ["new"]]) {
      expect(output(value)).not.toMatch(/CLI 会话|private-handle/);
    }
  });

  it("explains the affected versions for a CLI only and distinguishes member from group changes", () => {
    for (const adapter of ["mock", "connecter-remote", "chatbot-custom", null]) {
      expect(renderToStaticMarkup(<CliSessionHint member={{ kind: "agent", adapter }} />)).toBe("");
    }
    expect(renderToStaticMarkup(<CliSessionHint member={{ kind: "chatbot", adapter: "codex" }} />)).toBe("");
    const cli = renderToStaticMarkup(<CliSessionHint member={{ kind: "agent", adapter: "codex" }} />);
    expect(cli).toContain("保留会话");
    expect(cli).toContain("工作区或 CLI");
    expect(renderToStaticMarkup(<CliWorkspaceHint scope="group" />)).toContain("本群所有版本");
    expect(renderToStaticMarkup(<CliWorkspaceHint scope="member" />)).toContain("该成员所有版本");
  });
});
