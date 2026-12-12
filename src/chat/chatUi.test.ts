import { describe, expect, it } from "vitest";
import {
  agentReplyDefaultOpen,
  firstUnreadIndex,
  displayReply,
  formatQuotePrefix,
  isNearBottom,
  previewAgentReply,
  quoteForMessage,
} from "./chatUi";

describe("chatUi scroll helpers", () => {
  it("detects near-bottom within threshold", () => {
    expect(isNearBottom(920, 1000, 80, 80)).toBe(true);
    expect(isNearBottom(0, 1000, 80, 80)).toBe(false);
  });
});

describe("chatUi agent fold defaults", () => {
  it("keeps agent reply open only while streaming", () => {
    expect(agentReplyDefaultOpen(true)).toBe(true);
    expect(agentReplyDefaultOpen(false)).toBe(false);
  });

  it("builds a short preview for collapsed summary", () => {
    expect(previewAgentReply("hello world", 5)).toBe("hello…");
    expect(previewAgentReply("short", 20)).toBe("short");
    expect(previewAgentReply("", 20)).toBe("Agent 答复");
  });
});

describe("quote prefix and unread jump", () => {
  it("sends only the source ID and displays a readable reply label", () => {
    const content = formatQuotePrefix("msg-42") + "@Claude Code 接着看";
    expect(content).toBe("[引用消息 msg-42]\n@Claude Code 接着看");
    expect(displayReply(content, id => id === "msg-42" ? "Codex" : undefined))
      .toBe("引用 Codex 的消息\n@Claude Code 接着看");
    expect(displayReply(content, () => undefined)).toBe("引用了较早的消息\n@Claude Code 接着看");
  });

  it("leaves old quotes, inline examples and unrelated messages intact", () => {
    for (const content of ["「引用小王：旧消息」\n好", "请看 [引用消息 m1]\n示例", "[引用消息 m1] 不是独立行", "@Codex 开始"]) {
      expect(displayReply(content, () => "小王")).toBe(content);
    }
  });

  it("only quotes visible results from completed Agent or ChatBot replies", () => {
    const source = { id: "m1", status: "completed", content: "结果" };
    const agent = { kind: "agent", displayName: "A" } as const;
    const parts = [{ channel: "thinking", text: "隐藏" }];
    const hidden = { ...source, content: JSON.stringify({ v: 1, parts }) };
    expect(quoteForMessage(hidden, agent)).toBeNull();
    expect(quoteForMessage(source, { ...agent, kind: "user" })).toBeNull();
    expect(quoteForMessage({ ...source, status: "failed" }, agent)).toBeNull();
    parts.push({ channel: "final", text: "结果" });
    expect(quoteForMessage({ ...source, content: JSON.stringify({ v: 1, parts }) }, agent))
      .toEqual({ id: "m1", author: "A", excerpt: "结果" });
    expect(quoteForMessage(source, { ...agent, kind: "chatbot" })?.excerpt).toBe("结果");
  });

  it("maps unreadCount onto the visible message list", () => {
    expect(firstUnreadIndex(10, 0)).toBe(-1);
    expect(firstUnreadIndex(10, 3)).toBe(7);
    expect(firstUnreadIndex(2, 9)).toBe(0);
  });
});
