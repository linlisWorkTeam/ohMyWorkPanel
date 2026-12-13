import type { LogEntry, LogLevel } from "../types";

export type LogSearch = {
  level?: LogLevel;
  source?: string;
  text?: string;
  offset?: number;
  limit?: number;
  snapshot?: string;
};
export type LogPage = { entries: LogEntry[]; total: number; snapshot: string; expired: boolean };

// Only the newest page follows writes. An old request must never populate
// the next filter, a cleared list or a newly signed-in account.
export function watchLogs(query: LogSearch, fetch: (q: LogSearch) => Promise<LogPage>,
  publish: (page: LogPage | null) => void) {
  let active = true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  async function read() {
    const page = await fetch(query).catch(() => null);
    if (!active) return;
    publish(page);
    if (!query.snapshot) timer = setTimeout(read, 3000);
  }
  void read();
  return () => {
    active = false;
    clearTimeout(timer);
  };
}
