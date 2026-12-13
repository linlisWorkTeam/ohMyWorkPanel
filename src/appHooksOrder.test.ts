import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import ts from "typescript";
import { describe, expect, it } from "vitest";

describe("App.tsx hook order vs auth early returns", () => {
  it("does not call hooks after an invitation or login return (React #310)", () => {
    const src = readFileSync(resolve("src/App.tsx"), "utf8");
    const file = ts.createSourceFile("App.tsx", src, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
    const app = file.statements.find(
      (node): node is ts.FunctionDeclaration => ts.isFunctionDeclaration(node) && node.name?.text === "App",
    );
    if (!app?.body) throw Error("App function not found");

    // The next component may move to another file. Check only App's own body.
    const guards = app.body.statements.filter(ts.isIfStatement);
    const authReturns = ["inviteToken", 'session === "checking"', 'session === "login"'].map(condition => {
      const guard = guards.find(node => node.expression.getText(file).includes(condition));
      if (!guard) throw Error("Missing auth guard: " + condition);
      return guard.getStart(file);
    });
    const first = Math.min(...authReturns);
    const hooks: string[] = [];
    function check(node: ts.Node) {
      if (node.end < first) return;
      if (ts.isCallExpression(node) && node.getStart(file) >= first) {
        const name = node.expression.getText(file);
        if (/(^|\.)use[A-Z]/.test(name)) hooks.push(name);
      }
      ts.forEachChild(node, check);
    }
    check(app.body);
    expect(hooks).toEqual([]);
  });
});
