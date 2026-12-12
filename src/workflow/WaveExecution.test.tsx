import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { ProjectVersion, Wave } from "../types";
import { WaveExecution } from "./WaveExecution";

const wave = (id: string, idx: number, status: string, playState = "paused"): Wave => ({
  id, idx, title: "轮次" + idx, groupId: "g", versionId: "v", status, playState,
  phase: "", phaseCursor: "", summary: "", createdAt: 1, updatedAt: 1,
});

const render = (status: string, waves: Wave[], canManage = true, sender: string | null = "viewer") =>
  renderToStaticMarkup(
    <WaveExecution version={{ id: "v", status } as ProjectVersion}
      waves={waves} canManage={canManage} senderMemberId={sender} busy={false} dirty={false}
      members={[]} run={async () => {}}
      progress={[{ waveId: "foreign", stage: "done", reason: "unrelated feedback", tasks: [] }]} />,
  );

describe("Wave execution controls", () => {
  const pending = wave("second", 2, "pending");
  const previous = wave("first", 1, "done");

  it("orders reserved titles and resumes the next unfinished round as one version action", () => {
    const markup = render("wave_running", [pending, previous]);
    expect(markup.indexOf("轮次1")).toBeLessThan(markup.indexOf("轮次2"));
    expect(markup).toContain("继续执行");
    expect(markup).not.toMatch(/下一阶段|开始执行|unrelated feedback/);
    expect(render("wave_running", [previous])).not.toContain("继续执行");
  });

  it("never starts or resumes a version without approval and permissions", () => {
    for (const status of ["planning", "asking", "awaiting_acceptance", "awaiting_release", "released"]) {
      expect(render(status, [pending])).not.toContain("<button");
    }
    expect(render("ready", [pending], false)).not.toContain("<button");
    expect(render("ready", [pending], true, null)).toMatch(/<button[^>]+disabled[^>]*>开始执行/);
    expect(render("wave_running", [wave("first", 1, "running", "playing")])).toContain("暂停执行");
  });
});
