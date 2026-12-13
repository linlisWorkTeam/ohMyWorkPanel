import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { webAccounts, getAuthToken, setAuthToken } from "../api-web";

const row = {
  runId: "task-1", groupId: "g", groupName: "示例群", agentName: "示例代理",
  status: "completed", createdAt: 1729000000000, tokens: null,
};
const result = { totalRuns: 21, knownTokens: 12345, unknownRuns: 4, runs: [row] };
const noop = () => {};

afterEach(() => {
  setAuthToken(null);
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

it("limits the query to the viewer and excludes a delayed response after another login", async () => {
  const fetch = vi.fn(async () => Response.json(result));
  vi.stubGlobal("fetch", fetch);
  setAuthToken("one");
  const signal = new AbortController().signal;
  expect(await webAccounts.runs(0, signal)).toEqual(result);
  expect(fetch).toHaveBeenCalledWith("/api/account/runs?offset=0&limit=20", expect.objectContaining({
    cache: "no-store", redirect: "error", signal,
  }));
  const late = webAccounts.runs(20, signal);
  setAuthToken("two");
  await expect(late).rejects.toThrow();
  expect(fetch).toHaveBeenLastCalledWith("/api/account/runs?offset=20&limit=20", expect.anything());
  expect(getAuthToken()).toBe("two");
});

it("uses cross-page totals and renders IDs, timestamps, agents and unknown usage", async () => {
  const { RunPage } = await import("./AccountRuns");
  const html = render(<RunPage page={result} offset={20} onPage={noop} />);
  for (const word of ["运行总数", "21", "已知 Token", "12345", "用量未提供", "4", "示例群", "示例代理",
    "task-1", 'class="status completed">完成', "未提供", "第 2 / 2 页", "上一页", "下一页", new Date(row.createdAt).toISOString()]) {
    expect(html).toContain(word);
  }
  expect(html).toMatch(/aria-label="运行 task-1"[\s\S]*未提供/);
  expect(html).toMatch(/<button [^>]*disabled[^>]*>下一页/);
});

it("keeps genuine zero usage distinct from an unavailable total and empty history", async () => {
  const { RunPage } = await import("./AccountRuns");
  const unknown = { totalRuns: 1, unknownRuns: 1, knownTokens: null, runs: [row] };
  const zero = { totalRuns: 1, unknownRuns: 0, knownTokens: 0, runs: [{ ...row, tokens: 0 }] };
  const empty = { totalRuns: 0, unknownRuns: 0, knownTokens: null, runs: [] };
  const view = (page: typeof unknown | typeof zero) => render(<RunPage page={page} offset={0} onPage={noop} />);
  expect(view(unknown)).toContain("<dd>未提供</dd>");
  expect(view(unknown)).not.toContain("<dd>0</dd>");
  expect(view(zero)).toMatch(/已知 Token<\/dt><dd>0<\/dd>/);
  expect(view(zero)).toMatch(/aria-label="运行 task-1"[\s\S]*<dd>0<\/dd>/);
  expect(view(empty)).toContain("暂无可显示的任务");
});

it("keeps history readable if an old record has an out-of-range date", async () => {
  const { RunPage } = await import("./AccountRuns");
  const page = { ...result, runs: [{ ...row, createdAt: Number.MAX_SAFE_INTEGER }] };
  expect(render(<RunPage page={page} offset={0} onPage={noop} />)).toContain("创建时间</dt><dd>未提供");
});

it("drops stale history after revocation, failure and late replies from the previous page", async () => {
  vi.useFakeTimers();
  const { watchHistory } = await import("./runHistory");
  const publish = vi.fn();
  const runs = vi.fn().mockResolvedValueOnce(result).mockRejectedValueOnce(new Error("private details"));
  const stop = watchHistory({ runs }, 0, publish);
  await vi.advanceTimersByTimeAsync(0);
  expect(publish).toHaveBeenLastCalledWith({ page: result, offset: 0 });
  await vi.advanceTimersByTimeAsync(15000);
  expect(publish).toHaveBeenLastCalledWith("failed");
  stop();
  publish.mockClear();
  runs.mockResolvedValueOnce(result);
  const cancel = watchHistory({ runs }, 20, publish);
  cancel();
  await vi.advanceTimersByTimeAsync(0);
  expect(runs.mock.calls.at(-1)?.[1].aborted).toBe(true);
  expect(publish).not.toHaveBeenCalled();
});

it("returns to the first authorized page if group access shrinks during paging", async () => {
  vi.useFakeTimers();
  const { watchHistory } = await import("./runHistory");
  const publish = vi.fn();
  const reduced = { ...result, totalRuns: 1, unknownRuns: 1, knownTokens: null };
  const runs = vi.fn().mockResolvedValueOnce({ ...reduced, runs: [] }).mockResolvedValueOnce(reduced);
  const stop = watchHistory({ runs }, 20, publish);
  await vi.advanceTimersByTimeAsync(0);
  expect(runs.mock.calls.map(([offset]) => offset)).toEqual([20, 0]);
  expect(publish).toHaveBeenLastCalledWith({ page: reduced, offset: 0 });
  stop();
});
