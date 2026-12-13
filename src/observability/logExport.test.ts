import { expect, it, vi } from "vitest";
import { collectLogs } from "./logExport";

it("rejects a cleared or incomplete export without creating a partial download", async () => {
  const query = { text: "private search term", snapshot: "previous", offset: 50 };
  const row = { id: "entry", createdAt: 1, details: null, source: "logs", message: "summary", level: "info" };
  const first = { snapshot: "previous", expired: false, entries: Array(500).fill(row), total: 501 };
  for (const last of [
    { ...first, expired: true }, { ...first, entries: [] },
    { ...first, entries: [row], snapshot: "changed" }, { ...first, entries: [row], total: 502 },
  ]) {
    const read = vi.fn().mockResolvedValueOnce(first).mockResolvedValueOnce(last);
    await expect(collectLogs(query, read)).rejects.toThrow("日志已变化");
    expect(read.mock.calls.map(([q]) => q.offset)).toEqual([0, 500]);
  }
  const { blob } = await collectLogs(query, async () => ({ ...first, total: 1, entries: [row] }));
  expect(JSON.parse(await blob.text())).toEqual([row]);
});
