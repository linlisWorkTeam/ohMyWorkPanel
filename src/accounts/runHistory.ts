export const RUN_PAGE_SIZE = 20;

export type RunHistory = {
  totalRuns: number;
  knownTokens: number | null;
  unknownRuns: number;
  runs: {
    runId: string;
    groupId: string;
    groupName: string;
    agentName: string;
    status: string;
    createdAt: number;
    tokens: number | null;
  }[];
};

export type HistoryReader = { runs: (offset: number, signal: AbortSignal) => Promise<RunHistory> };
export type HistoryState = "loading" | "failed" | { page: RunHistory; offset: number };

// Removal may stop the server from forwarding any more events for a group.
// Revalidate only while the dialog is visible, and discard data if the check fails.
export function watchHistory(client: HistoryReader, offset: number, publish: (value: HistoryState) => void) {
  const controller = new AbortController();
  const { signal } = controller;
  let timer: ReturnType<typeof setTimeout>;
  async function load() {
    timer = setTimeout(() => {
      controller.abort();
      publish("failed");
    }, 10000);
    try {
      let page = await client.runs(offset, signal);
      if (signal.aborted) return;
      if (offset && !page.runs.length) {
        publish("loading");
        offset = 0;
        page = await client.runs(offset, signal);
      }
      if (signal.aborted) return;
      clearTimeout(timer);
      publish({ page, offset });
      timer = setTimeout(load, 15000);
    } catch {
      clearTimeout(timer);
      if (!signal.aborted) publish("failed");
    }
  }
  void load();
  return () => {
    controller.abort();
    clearTimeout(timer);
  };
}
