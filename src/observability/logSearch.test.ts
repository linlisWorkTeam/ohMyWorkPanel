import { expect, it, vi } from "vitest";
import { watchLogs, type LogPage } from "./logSearch";

it("refreshes only the latest page, drops late results and retries after an error", async () => {
  vi.useFakeTimers();
  try {
    const page = { entries: [], total: 0, snapshot: "test", expired: false };
    let complete!: (v: LogPage) => void;
    const read = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValueOnce(page)
      .mockReturnValueOnce(new Promise<LogPage>(resolve => { complete = resolve; })).mockResolvedValue(page);
    const publish = vi.fn();
    const stop = watchLogs({}, read, publish);
    await vi.advanceTimersByTimeAsync(2999);
    expect(publish).toHaveBeenLastCalledWith(null);
    await vi.advanceTimersByTimeAsync(1);
    expect(publish).toHaveBeenLastCalledWith(page);
    await vi.advanceTimersByTimeAsync(30000);
    expect(read).toHaveBeenCalledTimes(3);
    stop();
    complete(page);
    const close = watchLogs({ snapshot: page.snapshot }, read, publish);
    await vi.advanceTimersByTimeAsync(30000);
    expect(publish).toHaveBeenCalledTimes(3);
    expect(read).toHaveBeenCalledTimes(4);
    close();
  } finally {
    vi.useRealTimers();
  }
});
