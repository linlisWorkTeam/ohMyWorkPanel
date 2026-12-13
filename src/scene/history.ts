export type SceneHistory = {
  totalRuns: number;
  completed: number;
  running: number;
  queued: number;
  knownTokens: number | null;
  unknownRuns: number;
  hasMore: boolean;
  runs: Array<{
    runId: string;
    createdAt: number;
    elapsedMs: number | null;
    status: string;
    tokens: number | null;
  }>;
};
