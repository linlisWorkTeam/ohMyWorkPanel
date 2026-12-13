import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { Overview } from "./PlatformReport";
import { dateText, outcomeRate, pollMonitor, reportDates, type Counts } from "./report";

describe("platform report", () => {
  it("uses local midnight boundaries, Monday weeks and an inclusive final date", () => {
    const now = new Date(2026, 11, 13, 14, 59);
    expect(dateText(now)).toBe("2026-12-13");
    for (const [period, first] of [["today", 13], ["week", 7], ["month", 1]] as const) {
      expect(reportDates(period, "", "", now)).toEqual({
        from: new Date(2026, 11, first).getTime(), to: new Date(2026, 11, 14).getTime(),
      });
    }
    expect(reportDates("custom", "2026-12-30", "2026-12-31", now)).toEqual({
      from: new Date(2026, 11, 30).getTime(), to: new Date(2027, 0, 1).getTime(),
    });
    for (const date of ["", "2026-02-30", "2027-01-01"]) {
      expect(reportDates("custom", date, "2026-12-31", now)).toBeNull();
    }
  });
  it("keeps undecided outcomes and missing measurements separate", () => {
    const counts: Counts = {
      runs: 10, agents: 2, completed: 0, failed: 0, other: 3, queued: 6, running: 1,
      meanMs: null, timed: 0, knownUsdMicros: null, incompleteCosts: 10, knownTokens: null, unknownRuns: 10,
    };
    expect(outcomeRate(counts, "completed")).toBe("暂无结果");
    expect(renderToStaticMarkup(<Overview counts={counts} />)).not.toMatch(/NaN|0%|0 ms/);
    counts.completed = 2;
    counts.failed = 1;
    expect(outcomeRate(counts, "completed")).toBe("66.7%");
    expect(outcomeRate(counts, "failed")).toBe("33.3%");
  });
});

it("refreshes after failures without overlapping reads or publishing after exit", async () => {
  vi.useFakeTimers();
  try {
    let finish!: (value: number) => void;
    const pending = new Promise<number>(resolve => { finish = resolve; });
    const fetch = vi.fn().mockRejectedValueOnce(new Error("offline")).mockReturnValue(pending);
    const publish = vi.fn();
    const stop = pollMonitor(fetch, publish);
    await vi.advanceTimersByTimeAsync(19_999);
    expect(publish).toHaveBeenCalledWith(null);
    expect(fetch).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(fetch).toHaveBeenCalledTimes(2);
    stop();
    finish(3);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(fetch).toHaveBeenCalledTimes(2);
    expect(publish).toHaveBeenCalledTimes(1);
  } finally {
    vi.useRealTimers();
  }
});
