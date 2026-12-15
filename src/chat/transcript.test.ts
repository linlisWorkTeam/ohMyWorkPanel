import { expect, it } from "vitest";
import { causalMessages, presence, referencesIn, resultState } from "./transcript";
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
