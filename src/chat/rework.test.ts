import { describe, expect, it } from "vitest";
import type { Member, Message } from "../types";
import { messagesForDisplay } from "./chatUi";

const fields = { requesterMemberId: "bob", originalRunId: "original", round: 1, feedback: "公开意见", decision: true };
const command = '!rework {"action":"manual","feedback":"hidden"}';
const message: Message = {
  id: "msg", senderMemberId: "a", parentRunId: "run", groupId: "g", createdAt: 1, content: command, status: "streaming",
};
const members = [{ id: "a", kind: "agent" }, { id: "user", kind: "user" }] as Member[];

describe("rework decisions", () => {
  it("removes private administrator content and does not offer thinking or artifact channels", () => {
    const content = JSON.stringify({ v: 1, parts: [
      { channel: "final", text: "draft" }, { channel: "thinking", text: "private" },
    ] });
    const [visible] = messagesForDisplay([{ ...message, content, hasThinking: true, hasArtifact: true }], members, { run: fields });
    expect(visible.content).not.toMatch(/draft|private|!rework/);
    expect(visible.hasThinking).toBe(false);
    expect(visible.hasArtifact).toBe(false);
  });

  it("hides control lines from historical and streamed outputs and preserves user text", () => {
    const text = "public\n   " + command;
    const [history, stream, user] = messagesForDisplay([
      { ...message, parentRunId: null, content: text },
      { ...message, content: JSON.stringify({ v: 1, parts: [{ channel: "final", text: text.slice(0, -5) }] }) },
      { ...message, senderMemberId: "user", parentRunId: null, content: text },
    ], members);
    expect(history.content).toBe("public");
    expect(stream.content).not.toContain("!rework");
    expect(user.content).toBe(text);
  });
});
