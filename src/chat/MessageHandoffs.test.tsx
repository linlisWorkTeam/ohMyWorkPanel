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

it("labels only matched, delivered administrator handoffs and preserves normal handoff fields", () => {
  const content = "项目管理员已改派，以下是本次 A2A 交接记录。";
  const transfer = { ...card, fields: { ...card.fields!, objective: "项目管理员交接", paths: "无",
    nextSteps: "目标：第一行\n第二行\n记忆维护：由新管理员接手" } };
  const markup = (text: string, cards: HandoffCard[], parentRunId: string | null = null, status = "completed") =>
    renderToStaticMarkup(
      <MessageHandoffs members={members} message={{ ...message, content: text, createdAt: 1, status, parentRunId }}
        handoffs={cards} />,
    );
  const html = markup(content, [transfer]);
  expect(html).toContain('aria-label="项目管理员交接"');
  expect(html).toContain("Codex → Claude Code");
  expect(html).toContain("1970-01-01T00:00:00.001Z");
  for (const field of ["进度", "待办", "版本", "目标", "已确认决策", "记忆维护"]) {
    expect(html).toContain(`<dt>${field}</dt>`);
  }
  expect(html).toContain("<dd>第一行\n第二行</dd>");
  expect(html).toContain("<dd>由新管理员接手</dd>");
  expect(html).not.toContain("修改路径");
  expect(markup(content, [])).toBe("");
  expect(markup(content + "!", [transfer])).toContain("修改路径");
  expect(markup(content, [transfer], "real-run")).toContain("修改路径");
  expect(markup(content, [transfer], null, "streaming")).toContain("修改路径");
  for (const patch of [{ paths: "file.txt" }, { nextSteps: "目标：无\n记忆维护：" }]) {
    expect(markup(content, [{ ...transfer, fields: { ...transfer.fields, ...patch } }])).toContain("修改路径");
  }
  expect(markup(content, [card])).toContain("修改路径");
  expect(markup(content, [{ ...transfer, status: "invalid" }])).not.toContain("记忆维护");
});
