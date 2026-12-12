import { describe, expect, it } from "vitest";
import { findMentionedMemberIds } from "./mentions";
import type { Member } from "../types";

const member = (id: string, displayName: string): Member => ({
  id, groupId: "g", kind: "agent", displayName, avatarColor: "#000", roleDescription: "",
  isActive: true, adapter: "mock", executablePath: null, runtimeStatus: "ready", tags: "", createdAt: 0
});

describe("findMentionedMemberIds", () => {
  it("matches separate mentions and prefers full names", () => {
    const members = [member("short", "Codex"), member("long", "Codex 审查")];
    expect(findMentionedMemberIds("请 @Codex 审查 以及 @Codex", members)).toEqual(["long", "short"]);
  });

  it("keeps the first occurrence of each explicit mention, not roster or length order", () => {
    const members = [member("cc", "Claude Code"), member("c", "Claude"), member("x", "Codex")];
    expect(findMentionedMemberIds("@Codex @Claude Code @Codex 检查分支", members)).toEqual(["x", "cc"]);
    expect(findMentionedMemberIds("请 @Claude Code 改", members)).toEqual(["cc"]);
    expect(findMentionedMemberIds("@Claude，@Codex、@Claude Code：再确认", members)).toEqual(["c", "x", "cc"]);
  });

  it("recognizes literal names on mention boundaries and ignores inactive members", () => {
    const members = [member("a", "C++ (dev)"), member("b", "Dev"), { ...member("c", "Old"), isActive: false }];
    expect(findMentionedMemberIds("foo@Dev @Developer @Old\n@C++ (dev)! @Dev", members)).toEqual(["a", "b"]);
  });
});
