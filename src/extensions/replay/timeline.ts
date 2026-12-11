import { appendChannelDelta, parseMessageContent } from "../../chat/messageContent";
import type { ReplayData, ReplayMessage, ReplayRun, ReplayRunEvent } from "./format";

export type ReplayStep =
  | { at: number; kind: "message"; message: ReplayMessage }
  | { at: number; kind: "queue" | "settle"; run: ReplayRun }
  | { at: number; kind: "event"; event: ReplayRunEvent }
  | { at: number; kind: "snapshot" };

const priority: Record<ReplayStep["kind"], number> = { message: 0, queue: 1, event: 2, settle: 3, snapshot: 4 };
const terminal = new Set(["awaiting_review", "completed", "failed", "cancelled", "interrupted"]);
const parsePayload = (payload: string): Record<string, unknown> => {
  try {
    const value: unknown = JSON.parse(payload);
    return value && typeof value === "object" ? value as Record<string, unknown> : {};
  } catch {
    return {};
  }
};

export function makeTimeline(data: ReplayData): ReplayStep[] {
  const steps: ReplayStep[] = [
    ...data.messages.map((message): ReplayStep => ({ kind: "message", at: message.createdAt, message })),
    ...data.runs.flatMap((run): ReplayStep[] => [
      { kind: "queue", at: run.createdAt, run },
      ...(run.completedAt === null ? [] : [{ kind: "settle" as const, at: run.completedAt, run }]),
    ]),
    ...data.runEvents.map((event): ReplayStep => ({ kind: "event", at: event.createdAt, event })),
  ];
  if (!steps.length) return [];
  const latest = steps.reduce((max, step) => Math.max(max, step.at), 0);
  steps.push({ kind: "snapshot", at: Math.max(latest, data.exportedAt) });
  // Sort is stable; the exporter breaks equal-time ties within each source by durable row order.
  return steps.sort((a, b) => a.at - b.at || priority[a.kind] - priority[b.kind]);
}

export function replayDelays(steps: ReplayStep[]): number[] {
  let elapsed = 0;
  return steps.map((step, i) => {
    elapsed += i === 0 ? 0 : Math.min(2200, Math.max(36, step.at - steps[i - 1].at));
    return elapsed;
  });
}

export function labelStep(step: ReplayStep): string {
  switch (step.kind) {
    case "message": return "消息";
    case "queue": return "建单";
    case "settle": return "运行快照";
    case "snapshot": return "导出快照";
    case "event": return ({
      queued: "排队", started: "启动", delta: "输出片段", completed: "完成",
      awaiting_review: "待审阅", review_approved: "通过", review_rejected: "退回",
      failed: "失败", cancelled: "取消", interrupted: "中断",
    })[step.event.kind] ?? step.event.kind;
  }
}

function begin(run: ReplayRun): ReplayRun {
  return {
    ...run, startedAt: null, completedAt: null, outputMessageId: null,
    status: "queued", errorMessage: null, reviewStatus: null, reviewerMemberId: null,
    phase: "queued", phaseUpdatedAt: run.createdAt,
  };
}

export function createReplayProjector(data: ReplayData, steps: ReplayStep[]) {
  const sourceMessages = new Map(data.messages.map((message) => [message.id, message]));
  const sourceRuns = new Map(data.runs.map((run) => [run.id, run]));
  const outputIds = new Set(data.runs.flatMap((run) => run.outputMessageId ? [run.outputMessageId] : []));
  const messages = new Map<string, ReplayMessage>();
  const runs = new Map<string, ReplayRun>();
  const events: ReplayRunEvent[] = [];
  const restoreOutput = (source: ReplayRun) => {
    const original = source.outputMessageId && sourceMessages.get(source.outputMessageId);
    if (original && messages.has(original.id)) messages.set(original.id, original);
  };
  let applied = 0;
  return (position: number) => {
    const end = Math.min(position, steps.length);
    if (end < applied) {
      messages.clear();
      runs.clear();
      events.length = 0;
      applied = 0;
    }
    for (let i = applied; i < end; i++) {
      const step = steps[i];
      if (step.kind === "snapshot") {
        for (const message of data.messages) messages.set(message.id, message);
        for (const run of data.runs) runs.set(run.id, run);
      } else if (step.kind === "message") {
        const message = step.message;
        messages.set(message.id, outputIds.has(message.id) ?
          { ...message, content: "", status: "streaming" } : message);
      } else if (step.kind === "queue") {
        if (!runs.has(step.run.id)) runs.set(step.run.id, begin(step.run));
      } else if (step.kind === "settle") {
        restoreOutput(step.run);
        const previous = runs.get(step.run.id);
        // A later review decision belongs to its event, not to the execution end time.
        if (!previous || previous.status === "queued" || previous.status === "running") {
          const { run } = step;
          const reviewed = run.reviewStatus === "approved" || run.reviewStatus === "rejected";
          runs.set(run.id, {
            ...run, status: reviewed ? "awaiting_review" : run.status,
            reviewStatus: reviewed ? "pending" : run.reviewStatus,
          });
        }
      } else if (step.kind === "event") {
        const e = step.event;
        events.push(e);
        const source = sourceRuns.get(e.runId);
        if (!source) continue;
        const run = { ...(runs.get(e.runId) ?? begin(source)) };
        const payload = parsePayload(e.payload);
        switch (e.kind) {
          case "started":
            run.startedAt = source.startedAt ?? e.createdAt;
            run.outputMessageId = source.outputMessageId;
            run.status = "running";
            break;
          case "phase":
            if (typeof payload.phase === "string") {
              run.phase = payload.phase;
              run.phaseUpdatedAt = e.createdAt;
            }
            break;
          case "delta": {
            const message = source.outputMessageId && messages.get(source.outputMessageId);
            if (message && typeof payload.delta === "string") {
              messages.set(message.id, {
                ...message, content: appendChannelDelta(message.content,
                  typeof payload.channel === "string" ? payload.channel : null, payload.delta, payload.replace === true),
              });
            }
            break;
          }
          case "review_approved":
          case "review_rejected":
            run.reviewStatus = e.kind === "review_approved" ? "approved" : "rejected";
            run.status = e.kind === "review_approved" ? "completed" : "changes_requested";
            break;
          default:
            if (terminal.has(e.kind)) {
              run.status = e.kind as ReplayRun["status"];
              run.outputMessageId = source.outputMessageId;
              run.completedAt = source.completedAt ?? e.createdAt;
              if (e.kind === "awaiting_review") run.reviewStatus = "pending";
              if (e.kind === "failed") run.errorMessage = source.errorMessage ?? e.payload;
              const message = source.outputMessageId && messages.get(source.outputMessageId);
              if (message) messages.set(message.id, { ...message, status: e.kind === "awaiting_review" ? "completed" : e.kind });
            }
        }
        runs.set(run.id, run);
      }
    }
    applied = end;
    return { messages: [...messages.values()], runs: [...runs.values()], events: [...events] };
  };
}

export function projectReplay(data: ReplayData, steps: ReplayStep[], position: number) {
  return createReplayProjector(data, steps)(position);
}

export function recordedParts(content: string) {
  const parts = parseMessageContent(content)?.parts ?? [];
  return {
    thinking: parts.filter((p) => p.channel === "thinking").map((p) => p.text).join("\n"),
    artifact: parts.filter((p) => p.channel === "artifact").map((p) => p.text).join("\n"),
  };
}
