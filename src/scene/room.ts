import type { Group } from "../types";
import type { SceneAgent } from "./sceneModel";

export const themes = { default: "跟随应用", garden: "林间花园", ocean: "海岸", sunset: "日落" };
export const layouts = { zones: "按状态分区", rows: "并排工位", circle: "围桌" };
export const tones = { default: "跟随状态", mint: "薄荷", amber: "琥珀", blue: "海蓝", rose: "玫瑰" };
export const accessories = { default: "跟随工具", headphones: "耳机", crown: "王冠", visor: "护目镜", ears: "猫耳" };

export interface Costume {
  memberId: string;
  tone: keyof typeof tones;
  accessory: keyof typeof accessories;
}
export interface SceneRoom {
  revision: string;
  theme: keyof typeof themes;
  layout: keyof typeof layouts;
  actors: Costume[];
}

export function canDecorate(group: Group, viewerId?: string | null) {
  return !!viewerId && viewerId === group.ownerMemberId && !group.archived && !group.isSystem;
}

/** Keep the server revision when editing. Newly joined actors follow existing seats. */
export function roomDraft(agents: SceneAgent[], saved?: SceneRoom): SceneRoom {
  const rest = new Set(agents.map(agent => agent.id));
  const actors = (saved?.actors ?? []).filter(actor => rest.delete(actor.memberId));
  for (const memberId of rest) actors.push({ memberId, tone: "default", accessory: "default" });
  return { theme: saved?.theme ?? "default", layout: saved?.layout ?? "zones", revision: saved?.revision ?? "", actors };
}

export function seated(agents: SceneAgent[], room: SceneRoom): SceneAgent[] {
  const byId = new Map(agents.map(agent => [agent.id, agent]));
  return room.actors.flatMap(actor => {
    const current = byId.get(actor.memberId);
    return current ? [{ ...current, costume: actor }] : [];
  });
}

export const seatsPerPage = 12;

/** One page fits even when all twelve actors have the same status. */
export function arrangePage(agents: SceneAgent[], layout: SceneRoom["layout"]) {
  let lounge = 0, meeting = 0, desk = 0;
  return agents.map((agent, seat) => {
    const at = (x: number, y: number) => ({ ...agent, seat, x, y });
    if (layout === "circle") {
      const angle = 2 * Math.PI * seat / agents.length - Math.PI / 2;
      return at(Math.round(360 + 250 * Math.cos(angle)), Math.round(283 + 174 * Math.sin(angle)));
    }
    if (layout === "rows") return at(120 + seat % 4 * 160, 138 + Math.floor(seat / 4) * 140);
    if (agent.state === "idle") {
      const index = lounge++;
      return at(100 + index % 6 * 104, 411 + Math.floor(index / 6) * 55);
    }
    if (agent.state === "blocked") {
      const index = meeting++;
      return at(512 + index % 3 * 68, 143 + Math.floor(index / 3) * 66);
    }
    const index = desk++;
    return at(94 + index % 4 * 96, 124 + Math.floor(index / 4) * 96);
  });
}
