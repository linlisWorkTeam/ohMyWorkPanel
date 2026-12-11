import { describe, expect, it } from "vitest";
import { parseAttachments, verifyAttachment } from "./deliveries";
import { appendChannelDelta, parseMessageContent, projectContentForList } from "./messageContent";

const attachment = {
  id: "f7ae0c11-0f74-4354-82eb-409386f46481",
  name: "交付.zip",
  size: 3,
  sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
};

describe("message deliveries", () => {
  it("preserves attachments through streaming and list projection", () => {
    const content = JSON.stringify({ v: 1, parts: [{ channel: "thinking", text: "private" }], attachments: [attachment] });
    const updated = appendChannelDelta(content, "final", "ready");
    expect(parseMessageContent(updated)?.attachments).toEqual([attachment]);
    const projected = projectContentForList(updated);
    expect(projected.content).not.toContain("private");
    expect(parseMessageContent(projected.content)?.attachments).toEqual([attachment]);
  });

  it("rejects malformed references and verifies actual download bytes", async () => {
    expect(parseAttachments([{ ...attachment, id: "../../etc/passwd" }, { ...attachment, size: -1 }])).toEqual([]);
    await expect(verifyAttachment(new Blob(["abc"]), attachment)).resolves.toBeUndefined();
    await expect(verifyAttachment(new Blob(["abd"]), attachment)).rejects.toThrow("SHA-256");
    await expect(verifyAttachment(new Blob(["a"]), attachment)).rejects.toThrow("长度");
  });
});
