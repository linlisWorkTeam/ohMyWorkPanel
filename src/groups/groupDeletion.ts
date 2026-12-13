import { clearComposerDraft, composerDraftKey } from "../hooks/useComposerDraft";
import type { Group } from "../types";
import type { GroupProfile } from "./groupProfiles";

export type DeletionPreview = {
  groupId: string;
  name: string;
  workspacePath: string;
  archived: boolean;
  running: number;
  queued: number;
  waiting: number;
  goals: number;
  confirmation: string | null;
  blockedReason: string | null;
};

interface Client {
  previewGroupDeletion(groupId: string): Promise<DeletionPreview>;
  deleteProjectGroup(groupId: string, name: string, confirmation: string): Promise<{ groupId: string }>;
}

function project(group: Group) {
  return group.groupKind === "project" && !group.isSystem && !!group.id && !!group.name.trim();
}

export function canDeleteProject(group: Group, profile?: GroupProfile) {
  return project(group) && profile?.canManage === true && profile.groupId === group.id && profile.name === group.name;
}

// Names and paths can be shared. Match the ID as well as every visible identity field.
function matches(group: Group, preview: DeletionPreview) {
  return project(group) && preview.groupId === group.id && preview.name === group.name &&
    preview.workspacePath === group.workspacePath && preview.archived === !!group.archived &&
    [preview.running, preview.queued, preview.waiting, preview.goals].every(n => Number.isSafeInteger(n) && n >= 0);
}

export async function loadDeletion(client: Client, group: Group) {
  const preview = await client.previewGroupDeletion(group.id);
  if (!matches(group, preview) || !(preview.blockedReason || preview.confirmation?.trim())) {
    throw new Error("删除预览已变化。");
  }
  return preview;
}

export async function confirmDeletion(client: Client, group: Group, preview: DeletionPreview, input: string) {
  if (!matches(group, preview) || input !== group.name || preview.blockedReason !== null || !preview.confirmation?.trim()) {
    throw new Error("请重新核对项目和群名称。");
  }
  const result = await client.deleteProjectGroup(group.id, input, preview.confirmation);
  if (result.groupId !== group.id) throw new Error("删除结果与目标群不符。");
  return result.groupId;
}

// WebSocket notification and response can arrive in either order. Scope this
// handler to the signed-in workspace and cancel draft timers before clearing.
export function deletionHandler(options: {
  web: boolean; viewerId?: string; selected: () => string | undefined;
  reset: () => void; forget: (groupId: string) => void;
}) {
  const seen = new Set<string>();
  return (id: string, recipient?: string | null) => {
    if (!id || seen.has(id) || (recipient && recipient !== options.viewerId)) return;
    seen.add(id);
    if (id === options.selected()) options.reset();
    else options.forget(id);
    clearComposerDraft(composerDraftKey(id, options.web, options.viewerId));
  };
}
