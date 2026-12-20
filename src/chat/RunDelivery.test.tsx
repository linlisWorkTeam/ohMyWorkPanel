import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { RunDelivery, TaskRun } from "../types";
import { messagesForDisplay } from "./chatUi";
import { DeliveryValues, RunDeliveryButton } from "./RunDelivery";

const empty = { files: [], diff: null, tokens: null, tests: [], artifacts: [] };
const delivery: RunDelivery = { runId: "run", elapsedMs: 0, adapter: empty, reported: empty };

describe("run delivery", () => {
  it("offers on-demand evidence only on terminal runs with a possible result", () => {
    const html = (status: TaskRun["status"], startedAt: number | null) =>
      renderToStaticMarkup(<RunDeliveryButton run={{ id: "run", groupId: "g", status, startedAt }} />);
    for (const status of ["completed", "awaiting_review", "changes_requested"] as const) {
      expect(html(status, null)).toContain("交付结果");
    }
    for (const status of ["interrupted", "failed", "cancelled"] as const) {
      expect(html(status, 0)).toContain("交付结果");
      expect(html(status, null)).toBe("");
    }
    expect(html("running", 1)).toBe("");
    expect(html("queued", null)).toBe("");
  });

  it("preserves zero elapsed time but ignores placeholder and reported token counts", () => {
    const data = { ...delivery, adapter: { ...empty, tokens: 0, diff: "<script>x</script>" }, reported: { ...empty, tokens: 999 } };
    const html = renderToStaticMarkup(<DeliveryValues data={data} />);
    expect(html).toContain("0 毫秒");
    expect(html).not.toContain("999");
    expect(html).toContain("&lt;script&gt;x&lt;/script&gt;");
    expect(html).toContain('<th scope="row">Token</th><td>未提供</td><td>未提供</td>');
  });

  it.each([
    [null, "未提供"], [-1, "未提供"], [1234, "1234 毫秒"], [60000, "1 分钟"],
    [3600500, "1 小时 0.5 秒"], [86461250, "24 小时 1 分钟 1.25 秒"],
  ] as const)("renders the duration of this run without rounding %s", (elapsedMs, expected) => {
    const html = renderToStaticMarkup(<DeliveryValues data={{ ...delivery, elapsedMs }} />);
    expect(html).toContain(`<td colSpan="2">${expected}</td>`);
  });

  it.each([
    '!delivery {"artifacts":["private.zip"]}', '!version {"name":"v0.2.0","reason":"新需求"}',
    '!goal-change {"requestId":"hidden","goalId":"internal","action":"pause","plan":"wait"}',
    '!knowledge {"requestId":"internal","action":"delete"}',
    '!git {"action":"status"}', '!goal-plan {"plan":"测试","action":"assign","instruction":"私有"}',
    '!ask {"question":"哪些用户？"}', '!roadmap {"what":"这是建议"}',
    '!precheck {"decision":"pass","reason":"通过","issues":[],"risks":[]}',
    '!wave-plan {"title":"缓存","tasks":[]}', '!wave-check {"decision":"complete","reason":"全部通过"}',
  ])(
    "hides %s in streamed output but preserves examples and user messages", command => {
    const examples = ["~~~", command, "~~~", "    " + command].join("\n");
    const source = { id: "m", senderMemberId: "a", groupId: "g", createdAt: 1, status: "streaming",
      content: examples + "\n" + command, parentRunId: "r" };
    const messages = messagesForDisplay([source,
      { ...source, content: JSON.stringify({ v: 1, parts: [{ channel: "final", text: "进度\n" + command }] }) },
      { ...source, parentRunId: null, content: command },
    ], []);
    expect(messages[0].content).toBe(examples);
    expect(JSON.parse(messages[1].content).parts[0].text).toBe("进度");
    expect(messages[2].content).toBe(command);
  });

  afterEach(() => vi.unstubAllGlobals());
  it("issues a scoped Web GET for a single run", async () => {
    vi.stubGlobal("location", { protocol: "http:", host: "desktop.test" });
    const request = vi.fn(async () => Response.json(delivery));
    vi.stubGlobal("fetch", request);
    const { api } = await import("../api-web");
    expect(await api.getRunDelivery("r/test")).toEqual(delivery);
    expect(request).toHaveBeenCalledWith("/api/runs/r%2Ftest/delivery", expect.objectContaining({ method: "GET" }));
  });
});
