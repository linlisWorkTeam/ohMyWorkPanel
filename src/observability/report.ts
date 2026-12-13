export type Dimension = "global" | "group" | "agent" | "task" | "user" | "goal" | "model" | "version";
export type Period = "today" | "week" | "month" | "custom";
export type WindowQuery = { from: number; to: number; by: Dimension; offset: number };
export type Counts = {
  runs: number; agents: number; completed: number; failed: number; queued: number;
  running: number; other: number; timed: number; meanMs: number | null;
  knownUsdMicros: number | null; incompleteCosts: number;
  knownTokens: number | null; unknownRuns: number;
};
export type Report = {
  totals: Counts;
  totalRows: number;
  rows: Array<{ id: string; name: string; lastAt: number; counts: Counts }>;
};

export function dateText(value: Date) {
  return [value.getFullYear().toString().padStart(4, "0"), String(value.getMonth() + 1).padStart(2, "0"),
    String(value.getDate()).padStart(2, "0")].join("-");
}

function localDay(value: string) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return null;
  const day = new Date(value + "T00:00:00");
  return dateText(day) === value ? day : null;
}

export function reportDates(period: Period, start: string, end: string, now: Date) {
  const first = period === "custom" ? localDay(start) : localDay(dateText(now));
  const last = period === "custom" ? localDay(end) : localDay(dateText(now));
  if (!first || !last || last < first || first.getTime() < 0) return null;
  if (period === "week") first.setDate(first.getDate() - ((first.getDay() + 6) % 7));
  if (period === "month") first.setDate(1);
  // Advance the calendar, including 23 or 25 hour local days.
  last.setDate(last.getDate() + 1);
  return { from: first.getTime(), to: last.getTime() };
}

export function outcomeRate(counts: Counts, result: "completed" | "failed") {
  const decided = counts.completed + counts.failed;
  return decided ? (counts[result] * 100 / decided).toFixed(1) + "%" : "暂无结果";
}

export type Capacity = { available: number; total: number };
export type HostMetrics = {
  ts: number;
  cpuPct: number | null;
  memory: Capacity | null;
  disk: Capacity | null;
  receivedPerSec: number | null;
  sentPerSec: number | null;
};

// Schedule after the response so a slow host cannot build up pending requests.
export function pollMonitor<T>(fetchSample: () => Promise<T>, publish: (value: T | null) => void) {
  let active = true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  async function read() {
    const next = await fetchSample().catch(() => null);
    if (!active) return;
    publish(next);
    timer = setTimeout(read, 20_000);
  }
  void read();
  return () => {
    active = false;
    clearTimeout(timer);
  };
}

export type RuntimeMetrics = {
  onlineUsers: number | null;
  runnerSupported: boolean;
  tools: { id: string; name: string; installed: boolean; members: number; blocked: number }[];
};
