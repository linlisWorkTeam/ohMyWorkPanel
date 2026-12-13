import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { CollaborationCard, Message } from "../types";
import { Collaboration, CollaborationGuide } from "./Collaboration";
import { QueueBar } from "./QueueBar";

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
  it("distinguishes a chat responder from a disclosure authority", () => {
    const html = renderToStaticMarkup(<CollaborationGuide />);
    expect(html).toContain("ChatBot 可以发起请求");
    expect(html).toContain("不能批准向其他群分享信息");
  });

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

  it("shows one hop per card and never forwards another group's payload or route", () => {
    expect(render([entry])).toContain("第 1 层");
    for (const depth of [1, 2]) {
      const html = render([{
        ...entry, depth, status: "forwarded", waitMode: "hold", via: ["private group"],
        reason: "private reason", summary: "private summary",
      }]);
      expect(html).toContain(`第 ${depth} 层`);
      expect(html).toContain("转询中");
      expect(html).toContain("保留执行位");
      expect(html).not.toMatch(/private|授权摘要|再请求一次|已释放执行位/);
    }
    const accepted = render([{ ...entry, depth: 3, via: ["private group"] }]);
    expect(accepted).toContain("第 3 层");
    expect(accepted).toContain("授权摘要");
    expect(accepted).not.toContain("private group");
  });

  it("honors released slots while an ancestor is still forwarding, keeping older hold requests compatible", () => {
    const source = { ...entry, status: "forwarded", waitMode: "hold" } as const;
    const status = (card: CollaborationCard) => renderToStaticMarkup(
      <QueueBar state={{
        group: { id: "group", groupKind: "project", name: "本群", workspacePath: "", ownerMemberId: "owner",
          adminMemberId: "agent", createdAt: 1 },
        messages: [message], members: [], runs: [], collaborations: [card],
      }} queue={{ pending: [], waiting: [] }} members={[]} manager viewerId="owner" onAction={async () => {}} />,
    );
    const released = { ...source, holding: false };
    expect(render([released])).toContain("转询中");
    for (const html of [render([released]), status(released)]) {
      expect(html).toContain("已释放执行位");
      expect(html).not.toContain("保留执行位");
    }
    for (const card of [source, { ...source, holding: true }]) {
      expect(render([card])).toContain("保留执行位");
      expect(status(card)).toContain("保留执行位");
    }
  });

  it("rejects invalid depth and a fourth hop even when the payload includes a summary", () => {
    for (const depth of [0, -1, 4, 1.5, null, true, "2", {}, []]) {
      expect(render([{ ...entry, depth }])).toBe("");
    }
    expect(render([{ ...entry, depth: 3, status: "forwarded" }])).toBe("");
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
