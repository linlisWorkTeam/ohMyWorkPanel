import { describe, expect, it } from "vitest";
import type { Group } from "../types";
import { arrangePage, canDecorate, roomDraft, seated, seatsPerPage, type SceneRoom } from "./room";
import { projectSceneAgents } from "./sceneModel";

const agents = projectSceneAgents(["first", "next", "new"].map(id => ({ id, name: id, adapter: "codex" })),
  [{ memberId: "first", status: "running" }]);
const room: SceneRoom = {
  revision: "previous", layout: "circle", theme: "garden", actors: [
    { memberId: "gone", tone: "rose", accessory: "visor" },
    { memberId: "next", tone: "blue", accessory: "ears" },
    { memberId: "next", tone: "rose", accessory: "crown" },
    { memberId: "first", tone: "mint", accessory: "headphones" },
  ],
};

describe("shared playground", () => {
  it("binds appearance to active IDs without changing the underlying member or status", () => {
    const draft = roomDraft(agents, room);
    expect(draft.revision).toBe("previous");
    const visible = seated(agents, draft);
    expect(visible.map(a => a.id)).toEqual(["next", "first", "new"]);
    expect(visible[0].costume?.tone).toBe("blue");
    expect(visible[1]).toMatchObject({ state: "working", adapter: "codex", costume: { accessory: "headphones" } });
    expect(visible[2].costume).toEqual({ memberId: "new", tone: "default", accessory: "default" });
    expect(agents.map(a => a.id)).toEqual(["first", "next", "new"]);
    expect(agents[0].costume).toBeUndefined();
    expect(room.actors).toHaveLength(4);
  });

  it("requires the creator's own seat, with no fallback to a different viewer", () => {
    const group = { ownerMemberId: "owner" } as Group;
    expect(canDecorate(group, "owner")).toBe(true);
    for (const viewer of [null, undefined, "admin", "visitor", ""]) expect(canDecorate(group, viewer)).toBe(false);
    expect(canDecorate({ ...group, archived: true }, "owner")).toBe(false);
    expect(canDecorate({ ...group, isSystem: true }, "owner")).toBe(false);
  });

  it("keeps every full page inside the canvas, including crowded waiting and meeting areas", () => {
    for (const layout of ["zones", "circle", "rows"] as const) {
      for (const state of ["idle", "blocked", "working"] as const) {
        const full = Array.from({ length: seatsPerPage }, (_, i) => ({ ...agents[0], id: String(i), state }));
        const page = arrangePage(full, layout);
        for (const { x, y } of page) {
          expect(x >= 36 && x <= 684 && y >= 94 && y <= 490).toBe(true);
          expect(page.filter(p => Math.abs(x - p.x) < 56 && Math.abs(y - p.y) < 54)).toHaveLength(1);
        }
      }
    }
  });
});
