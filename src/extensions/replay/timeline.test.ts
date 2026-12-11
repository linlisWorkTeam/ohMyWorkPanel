import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { createElement } from "react";
import { PreviewMessage } from "../../design/PreviewMessage";
import { ChatTranscript } from "../../shell/ChatTranscript";
import { validateReplay } from "./format";
import { makeTimeline, projectReplay, recordedParts, replayDelays } from "./timeline";
import demo from "./standalone/rsi.wpreplay.json";

describe("WorkPanel log playback", () => {
  const data = validateReplay(demo);
  const steps = makeTimeline(data);
  const first = data.runs[0];
  const byId = (position: number) => projectReplay(data, steps, position).runs.find((r) => r.id === first.id);
  const afterEvent = (kind: string, id = first.id) =>
    steps.findIndex((s) => s.kind === "event" && s.event.kind === kind && s.event.runId === id) + 1;

  it("uses recorded output only as its delta events are reached", () => {
    const cursor = afterEvent("delta");
    const before = projectReplay(data, steps, cursor - 1);
    const after = projectReplay(data, steps, cursor);
    expect(before.messages.find((m) => m.id === first.outputMessageId)?.content).toBe("");
    expect(after.messages.find((m) => m.id === first.outputMessageId)?.content).toContain("Exp 初版已落盘");
    expect(after.messages.some((m) => m.content.includes("离线编译变体"))).toBe(false);
  });

  it("keeps execution, approval, retry and partial output separate", () => {
    expect(byId(afterEvent("started"))?.status).toBe("running");
    expect(byId(afterEvent("awaiting_review"))?.reviewStatus).toBe("pending");
    expect(byId(afterEvent("review_rejected"))?.status).toBe("changes_requested");
    const final = projectReplay(data, steps, steps.length);
    expect(final.runs.find((r) => r.id === "open-batch")?.status).toBe("failed");
    expect(final.runs.find((r) => r.id === "resume-opencode")?.status).toBe("queued");
    expect(final.messages.find((m) => m.id === "open-batch-output")?.content).toContain("9 题落盘");
    expect(final.events).toHaveLength(data.runEvents.length);
  });

  it("supports deterministic seeking, real timestamps and compacted idle gaps", () => {
    expect(projectReplay(data, steps, 0).messages).toEqual([]);
    expect(projectReplay(data, steps, steps.length).messages).toEqual(data.messages);
    expect(projectReplay(data, steps, steps.length).runs).toEqual(data.runs);
    expect(steps.at(-1)?.at).toBe(data.exportedAt);
    expect(replayDelays(steps).at(-1)).toBeLessThan(60_000);
  });

  it("rejects unsupported schemas, bad references and duplicate IDs", () => {
    expect(() => validateReplay({ ...data, version: 2 })).toThrow(/格式/);
    expect(() => validateReplay({ ...data, members: [...data.members, data.members[0]] })).toThrow(/重复/);
    expect(() => validateReplay({ ...data, runEvents: [{ ...data.runEvents[0], runId: "outside" }] })).toThrow(/运行事件/);
  });

  it("renders the same shared message body without live mutations", () => {
    const run = { ...first, groupId: data.group.id, status: "running" as const, completedAt: null };
    const message = { ...data.messages[1], groupId: data.group.id, status: "streaming" };
    const recorded = recordedParts(message.content);
    const core = { message, members: [], run, viewerMemberId: null };
    const live = renderToStaticMarkup(createElement(PreviewMessage, core));
    const replay = renderToStaticMarkup(createElement(PreviewMessage, { ...core, recorded }));
    expect(live).toContain('class="messageBody"');
    expect(replay).toContain('class="messageBody"');
    expect(replay).toContain("139 项解释器");
    expect(replay).not.toContain("通过审阅");
    const classic = renderToStaticMarkup(createElement(ChatTranscript, {
      messages: [message], members: [], runs: [run], viewerMemberId: null,
      replay: { now: data.exportedAt, parts: new Map([[message.id, recorded]]) },
    }));
    expect(classic).toContain('class="wp-bub"');
    expect(classic).not.toContain(">停止<");
  });
});
