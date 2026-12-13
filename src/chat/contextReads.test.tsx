import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Member, Message, TaskRun } from "../types";
import { messagesForDisplay } from "./chatUi";
import { RunResult } from "./RunResult";

const run: TaskRun = {
  id: "r", groupId: "g", rootMessageId: "q", agentMemberId: "a", status: "completed",
  parentRunId: null, depth: 0, outputMessageId: "m", reviewStatus: null, reviewerMemberId: null,
  errorMessage: null, createdAt: 1, startedAt: 1, completedAt: 2,
};
const message: Message = {
  id: "m", groupId: "g", senderMemberId: "a", parentRunId: "r", status: "completed", createdAt: 2,
  content: "已完成", hasThinking: true, hasArtifact: true,
};
const roster = [{ id: "u", kind: "user" }, { id: "a", kind: "agent" }, { id: "b", kind: "chatbot" }] as Member[];
const control = '!context-read {"kind":"history","query":"private-lookup"}';

describe("active context lookup", () => {
  function render(value: unknown, detail = false) {
    const result = Object.assign({ ...run }, { contextReads: value });
    return renderToStaticMarkup(<RunResult run={result} scope={{ runs: [result] }} detail={detail} />);
  }

  it("lists projected results in order, including zero, without disclosing request data", () => {
    for (const detail of [true, false]) {
      const html = render([{ kind: "history", count: 0, query: "private" }, { kind: "knowledge", count: 10, items: ["private"] }], detail);
      expect(html).toMatch(/用户原文 · 0 条.*项目知识 · 10 条/);
      expect(html).not.toContain("private");
    }
  });

  it("omits legacy, empty and untrusted records", () => {
    for (const value of [undefined, null, {}, [], [null], [{ kind: "other", count: 0 }],
      ...[-1, 0.5, 11, "0", undefined].map(count => [{ kind: "history", count }])]) {
      expect(render(value)).not.toMatch(/主动检索|用户原文|项目知识/);
    }
  });

  it("does not open raw channels for a lookup, even for a plain answer or missing parent link", () => {
    const content = JSON.stringify({ v: 1, parts: [{ channel: "thinking", text: "private" },
      { channel: "artifact", text: "private" }, { channel: "final", text: "已完成" }] });
    const result = { ...run, contextReads: [{ kind: "knowledge" as const, count: 0 }] };
    const [answer, legacy] = messagesForDisplay([{ ...message, content }, { ...message, parentRunId: null }], roster, {}, [result]);
    for (const visible of [answer, legacy]) {
      expect(visible.content).toContain("已完成");
      expect(visible.content).not.toContain("private");
      expect(visible.hasThinking || visible.hasArtifact).toBeFalsy();
    }
    expect(message.hasThinking).toBe(true);
  });

  it("hides partial or malformed controls in Agent replies, including unbound historical messages", () => {
    for (const line of [control, "    " + control, "~~~\n" + control + "\n~~~", "!context-read {\nprivate-lookup\n}",
      "!context-read=private-lookup", "!", "状态\n !contex", "\t!context-rea"]) {
      const [live, legacy] = messagesForDisplay([
        { ...message, status: "streaming", content: line },
        { ...message, parentRunId: null, senderMemberId: "b", content: control },
      ], roster);
      for (const item of [live, legacy]) {
        expect(item.content).not.toMatch(/!|private-lookup/);
        expect(item.hasThinking || item.hasArtifact).toBeFalsy();
      }
    }
  });

  it("keeps user commands, quoted lines and ordinary inline explanations", () => {
    const examples = [
      { ...message, senderMemberId: "u", parentRunId: null, content: control },
      { ...message, content: "举例 " + control + "\n> " + control },
      { ...message, content: "完成！" },
    ];
    expect(messagesForDisplay(examples, roster)).toEqual(examples);
  });
});
