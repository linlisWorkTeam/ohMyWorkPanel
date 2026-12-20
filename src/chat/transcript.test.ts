import { expect, it } from "vitest";
import { causalMessages, displayedRun, emptyFinal, finalText, presence, referencesIn, resultState } from "./transcript";
import { markdownToHtml } from "./markdownLite";
import type { Member, Message, TaskRun } from "../types";

it("distinguishes unbound accounts, unknown presence and known presence", () => {
  const user = { authUserId: "a" } as Member;
  expect(presence({} as Member, new Set())).toBe("未绑定账号");
  expect(presence(user, null)).toBe("状态未知");
  expect(presence(user, new Set())).toBe("离线");
  expect(presence(user, new Set(["a"]))).toBe("在线");
});

it("keeps tied replies after their request without mutating history", () => {
  const messages = ["out","root","next"].map(id => ({ id, createdAt: 1 } as Message));
  const run = {outputMessageId:"out",rootMessageId:"root",status:"completed"} as TaskRun;
  expect(causalMessages(messages,[run]).map(m=>m.id)).toEqual(["root","out","next"]);
  expect(messages[0].id).toBe("out");
  expect(resultState({...messages[0],status:"failed"},run)).toEqual({failed:true,reviewable:false});
  expect(resultState(messages[0],run).reviewable).toBe(true);
});

it("keeps paths and hashes intact without turning files or scripts into links", () => {
  const hash = "b".repeat(64);
  const text = "[file](C:/a b/c.txt) https://example.org " + hash + " [x](javascript:alert(1))";
  expect(referencesIn(text)).toEqual(["C:/a b/c.txt", hash]);
  const html = markdownToHtml(text);
  expect(html.match(/<a /g)).toHaveLength(1);
  expect(html).toContain('href="https://example.org"');
  expect(html).toContain("本地路径");
});

it("prefers a matching failed response without rewriting this or another group's run", () => {
  const run = { groupId: "group", status: "completed", outputMessageId: "reply", reviewStatus: "approved" } as TaskRun;
  const message = { groupId: "group", id: "reply", status: "failed" } as Message;
  expect(displayedRun(run, message)?.status).toBe("failed");
  expect(run.status).toBe("completed");
  expect(displayedRun(run, { ...message, id: "other" })).toBe(run);
  expect(displayedRun(run, { ...message, groupId: "other" })).toBe(run);
  expect(displayedRun(run, { ...message, status: "completed" })).toBe(run);
  expect(displayedRun(undefined, message)).toBeUndefined();
});

it("distinguishes an empty final from unloaded history and tool-only records", () => {
  const run = { groupId: "group", status: "completed", outputMessageId: "reply" } as TaskRun;
  const tool = { channel: "artifact", text: "file" };
  const output = (final: string) => JSON.stringify({ v: 1, parts: [
    { channel: "thinking", text: "draft" }, tool,
    { channel: "final", text: "" }, { channel: "final", text: final },
  ] });
  const message = { id: "reply", groupId: "group", content: output("  ") } as Message;
  expect(emptyFinal(run, message)).toBe(true);
  expect(emptyFinal(run, undefined)).toBe(false);
  expect(emptyFinal(run, { ...message, id: "other" })).toBe(false);
  expect(emptyFinal({ ...run, status: "failed" }, message)).toBe(false);
  expect(emptyFinal(run, { ...message, content: output("answer") })).toBe(false);
  expect(finalText(output("answer")).trim()).toBe("answer");
  expect(finalText("plain **answer**")).toBe("plain **answer**");
});
