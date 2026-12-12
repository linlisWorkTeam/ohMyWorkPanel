import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { CollaborationCard, Message } from "../types";
import { Collaboration } from "./Collaboration";

const entry: CollaborationCard = {
  id: "opaque", messageId: "current", direction: "outgoing", peerName: "同名组", scope: "tasks",
  question: "<b>进度？</b>", status: "accepted", summary: "<em>完成</em>",
};
const message: Message = {
  id: entry.messageId, senderMemberId: "agent", groupId: "group", parentRunId: "r", createdAt: 1, status: "completed",
  content: '!collab {"group":"同名组","scope":"tasks","question":"仅示例"}',
};
const render = (cards: unknown, msg: Message = message, user = false) =>
  renderToStaticMarkup(<Collaboration cards={cards as CollaborationCard[]} groupId="group" message={msg} user={user} />);

describe("cross-group approvals", () => {
  it("renders only accepted summaries as plain text, with an explicit direction and scope", () => {
    const html = render([entry]);
    expect(html).toContain("发往 同名组");
    expect(html).toContain("任务");
    expect(html).toContain("&lt;b&gt;进度？&lt;/b&gt;");
    expect(html).toContain("&lt;em&gt;完成&lt;/em&gt;");
    expect(html).not.toMatch(/opaque|current|<em>|!collab/);
    expect(render([{ ...entry, direction: "incoming" }], message, true)).toContain("来自 同名组");
    for (const status of ["pending", "rejected", "unavailable"]) {
      const closed = render([{ ...entry, status }]);
      expect(closed).toContain("同名组");
      expect(closed).not.toMatch(/完成|授权摘要/);
    }
  });

  it("never joins groups or accepts ambiguous receipts, ordinary text or malformed metadata", () => {
    expect(render([])).toBe("");
    expect(render([entry], { ...message, groupId: "same-name-other-id" })).toBe("");
    expect(render([entry], { ...message, status: "streaming" })).toBe("");
    expect(render([entry], message, true)).toBe("");
    expect(render([entry, { ...entry, id: "different" }])).toBe("");
    expect(render([entry, { ...entry, messageId: "other" }])).toBe("");
    for (const payload of [null, {}, [null], [0], ...[
      { scope: "constructor" }, { direction: "forward" }, { status: "toString" }, { peerName: {} },
      { question: ["bad"] }, { question: "长".repeat(501) }, { id: "" }, { summary: null },
      { messageId: "other" }, { summary: "⛵".repeat(2001) }, { groupId: "foreign" },
    ].map(fields => [{ ...entry, ...fields }])]) {
      expect(render(payload)).toBe("");
    }
  });
});
