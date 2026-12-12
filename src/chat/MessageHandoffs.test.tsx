import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { HandoffCard } from "../types";
import { MessageHandoffs } from "./MessageHandoffs";

const members = [{ id: "a", displayName: "Codex" }, { id: "b", displayName: "Claude Code" }];
const message = { id: "source", senderMemberId: "a" };
const card: HandoffCard = {
  sourceMessageId: "source", sourceMemberId: "a", targetMemberId: "b", status: "delivered",
  fields: {
    objective: "目标 A", completed: "已完成 B", paths: "src/chat", decisions: "保持接口",
    verification: "<img src=x>", openIssues: "无", nextSteps: "验证结果",
  },
};
const render = (handoffs?: HandoffCard[]) => renderToStaticMarkup(
  <MessageHandoffs message={message} members={members} handoffs={handoffs} />,
);

describe("message handoffs", () => {
  it("requires a server card matching both this message and its sender", () => {
    expect(render()).toBe("");
    expect(render([{ ...card, sourceMessageId: "another" }, { ...card, sourceMemberId: "another" }])).toBe("");
  });

  it("keeps independent recipients and renders field values as plain text", () => {
    const html = render([card, { ...card, targetMemberId: "removed", status: "invalid", fields: null }]);
    expect(html).toContain("Claude Code");
    expect(html).toContain("已移除成员");
    expect(html).toContain("&lt;img src=x&gt;");
    expect(html).not.toContain("<img");
  });

  it("never exposes fields for a failed handoff or calls an empty payload delivered", () => {
    for (const failed of [{ ...card, status: "invalid" as const }, { ...card, fields: null }]) {
      const html = render([failed]);
      expect(html).toContain("未交接");
      expect(html).not.toContain("<dd>");
    }
  });
});
