import { renderToStaticMarkup as render } from "react-dom/server";
import { expect, it, vi } from "vitest";
import { GroupSettingsView } from "./GroupSettingsView";
import { GroupDirectory } from "./GroupProfileSettings";
import { ProjectWorkflowView } from "../workflow/ProjectWorkflowView";
import type { Group, Member, TaskRun } from "../types";

const group = { id: "g", name: "同名项目", groupKind: "project", workspacePath: "/old", ownerMemberId: "creator" } as Group;
const agent = { groupId: "g", id: "bot", displayName: "开发", kind: "agent", adapter: "codex",
  workspacePath: "/old/nested", isActive: true } as Member;
const noop = () => {};
const props = { group, members: [agent], onGroupPatch: noop, onMemberPatch: noop, onError: noop };

function directory(canManage: boolean, groupId = group.id) {
  const profile = { groupId, name: group.name, avatar: null, canEdit: canManage, canManage };
  return { profiles: new Map([[group.id, profile]]), save: vi.fn(), reload: vi.fn(), refreshWorkspace: vi.fn() };
}

it("allows an authorized creator to enter a path without browsing or editing individual Agent paths", () => {
  for (const page of [
    <GroupSettingsView {...props} isAdmin={false} />,
    <ProjectWorkflowView {...props} runs={[]} canManage isAdmin={false} />,
  ]) {
    const view = (allowed: boolean, id = group.id) => render(<GroupDirectory.Provider value={directory(allowed, id)}>
      {page}
    </GroupDirectory.Provider>);
    const owner = view(true);
    expect(owner).toContain('aria-label="群工作目录"');
    expect(owner).toContain("工作目录绝对路径");
    expect(owner).toContain("更新群工作区");
    expect(owner).not.toMatch(/server-path-picker|新建文件夹|改工作区/);
    expect(view(false)).not.toContain("更新群工作区");
    expect(view(true, "another")).not.toContain("更新群工作区");
  }
});

it("shows the same scope and refreshed paths in settings, and blocks running work", async () => {
  const { GroupWorkspace } = await import("./GroupWorkspace");
  const view = (patch: Partial<Group>, runs: TaskRun[] = []) => render(<GroupDirectory.Provider value={directory(true)}>
    <GroupWorkspace {...props} isAdmin group={{ ...group, ...patch }} members={[agent,
      { ...agent, groupId: "another", id: "foreign", workspacePath: "/private" }]} runs={runs} />
  </GroupDirectory.Provider>);
  const html = view({});
  for (const value of ["相对路径", "项目历史", "记忆", "不移动", "CLI 会话", "Git", "/old/nested", "更新群工作区"]) {
    expect(html).toContain(value);
  }
  expect(html).not.toContain("/private");
  expect(view({}, [{ groupId: "g", status: "running" } as TaskRun])).toContain("有任务正在运行");
  for (const patch of [{ archived: true }, { isSystem: true }, { groupKind: "chat" }]) {
    expect(view(patch)).not.toMatch(/更新群工作区|server-path-picker/);
  }
});

it("refreshes the whole snapshot only after the server confirms the requested group", async () => {
  const { switchWorkspace } = await import("./workspaceSwitch");
  const refresh = vi.fn().mockResolvedValue(undefined);
  const update = vi.fn().mockResolvedValue({ ...group, workspacePath: "/canonical" });
  expect(await switchWorkspace(update, group, group.workspacePath, refresh)).toBe("unchanged");
  expect(update).not.toHaveBeenCalled();
  expect(await switchWorkspace(update, group, "/new", refresh)).toBe("changed");
  expect(update).toHaveBeenCalledExactlyOnceWith(group.id, "/new");
  expect(refresh).toHaveBeenCalledExactlyOnceWith(group.id);
  expect(update).toHaveBeenCalledBefore(refresh);
  update.mockResolvedValueOnce(group);
  expect(await switchWorkspace(update, group, "/old/.", refresh)).toBe("unchanged");
  update.mockResolvedValueOnce({ ...group, id: "another" });
  await expect(switchWorkspace(update, group, "/new", refresh)).rejects.toThrow();
  expect(refresh).toHaveBeenCalledTimes(2);
});

it("distinguishes rejected writes from a refresh failure without retrying a switch", async () => {
  const { switchWorkspace } = await import("./workspaceSwitch");
  const refresh = vi.fn().mockRejectedValue(new Error("offline"));
  const update = vi.fn().mockRejectedValueOnce(new Error("Git 写入中")).mockResolvedValue({ ...group, workspacePath: "/new" });
  for (const path of ["", "relative", "/", "D:\\"]) {
    await expect(switchWorkspace(update, group, path, refresh)).rejects.toThrow();
  }
  expect(update).not.toHaveBeenCalled();
  await expect(switchWorkspace(update, group, "/new", refresh)).rejects.toThrow("Git 写入中");
  expect(refresh).not.toHaveBeenCalled();
  expect(await switchWorkspace(update, group, "/new", refresh)).toBe("refresh-needed");
  expect(update).toHaveBeenCalledTimes(2);
});
