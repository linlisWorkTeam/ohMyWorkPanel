import { renderToStaticMarkup as render } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { FeatureKanban, RoadmapView } from "./PmPanel";
import { canManageRoadmap, projectRoadmap } from "./roadmapUi";
import type { Feature, FeatureTask, Group, RoadmapItem } from "../types";

const group = { id: "project", ownerMemberId: "author", groupKind: "project" } as Group;
const entry = { groupId: group.id, priority: "medium", createdAt: 1, status: "backlog" };
const item = { ...entry, id: "road", title: "Readable roadmap" } as RoadmapItem;
const feature = { ...entry, id: "feat", title: "Readable feature" } as Feature;
const task = { id: "work", featureId: feature.id, title: "Readable task", done: true } as FeatureTask;
const board = { groupId: group.id, items: [item], features: [feature], tasks: [task] };
const view = { ...board, members: [], roadmapItems: board.items, onUpdate() {}, onError() {} };

describe("classic roadmap and feature controls", () => {
  it("requires an active project and a creator or platform administrator", () => {
    expect(canManageRoadmap(group, false, false)).toBe(false);
    expect(canManageRoadmap(group, true, false)).toBe(true);
    expect(canManageRoadmap(group, false, true)).toBe(true);
    for (const change of [{ archived: true }, { isSystem: true }, { groupKind: "chat" }, { groupKind: "other" }]) {
      expect(canManageRoadmap({ ...group, ...change }, true, true)).toBe(false);
    }
  });

  it("keeps roadmap binding, tasks and feature moves in the requested project", () => {
    const foreign = { groupId: "other", id: "away" };
    expect(projectRoadmap(group.id, {
      groupId: group.id,
      items: [item, { ...item, ...foreign }],
      features: [feature, { ...feature, ...foreign }],
      tasks: [task, { ...task, featureId: "away" }],
    })).toEqual(board);
    expect(() => projectRoadmap("other", board)).toThrow();
  });

  it("lets viewers read existing cards and checklist completion without mutation controls", () => {
    const roadmap = render(<RoadmapView {...view} canManage={false} />);
    const empty = render(<RoadmapView {...view} items={[]} canManage={false} />);
    const features = render(<FeatureKanban {...view} canManage={false} />);
    expect(roadmap).toContain(item.title);
    expect(roadmap).not.toContain("一键 checklist");
    expect(features).toContain(feature.title);
    expect(features).toContain(task.title);
    expect(features).toContain("1/1");
    expect(roadmap + empty + features).not.toMatch(/新建|创建路线图项|编辑|删除|一键 checklist|draggable="true"|添加子任务|<input|feature-status-jump/);
  });

  it("preserves editing, checklist generation and drag and drop for managers", () => {
    const roadmap = render(<RoadmapView {...view} canManage />);
    const features = render(<FeatureKanban {...view} canManage />);
    expect(roadmap).toContain("一键 checklist");
    expect(roadmap).toContain("编辑");
    expect(features).toContain("新建功能");
    expect(features).toContain('draggable="true"');
    expect(features).toContain("feature-status-jump");
  });
});
