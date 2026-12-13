import type { Group } from "../types";
import type { GroupProfile } from "./groupProfiles";

export type ArchivePreview = {
  groupId: string;
  archived: boolean;
  running: number;
  queued: number;
  waiting: number;
  goals: number;
  confirmation: string | null;
  blockedReason: string | null;
};

type ArchiveClient = {
  previewGroupArchive(groupId: string, archived: boolean): Promise<ArchivePreview>;
  applyGroupArchive(groupId: string, archived: boolean, confirmation: string | null): Promise<Group>;
};

export const archiveChanged = "群内工作或确认已变化，请重新预览后再确认。";
export const archiveForbidden = "无权归档或恢复该群。";

export function canArchive(group: Group, profile?: GroupProfile) {
  return !!profile && !group.isSystem && group.id === profile.groupId &&
    (group.archived ? profile.canManage === true : profile.canEdit && profile.canManage !== false);
}

function matches(group: Group, preview: ArchivePreview) {
  const counts = [preview.running, preview.queued, preview.waiting, preview.goals];
  return preview.groupId === group.id && preview.archived === !group.archived
    && counts.every(n => Number.isSafeInteger(n) && n >= 0)
    && !!(preview.blockedReason || preview.confirmation || counts.every(n => !n));
}

export async function loadArchive(client: ArchiveClient, group: Group) {
  const preview = await client.previewGroupArchive(group.id, !group.archived);
  if (!matches(group, preview)) throw new Error("群状态已变化，请重新打开。");
  return preview;
}

export async function confirmArchive(client: ArchiveClient, group: Group, preview: ArchivePreview) {
  if (group.isSystem || !matches(group, preview) || preview.blockedReason) throw new Error("无法确认当前工作。");
  try {
    const updated = await client.applyGroupArchive(group.id, preview.archived, preview.confirmation);
    if (updated.id !== group.id || updated.archived !== preview.archived) throw new Error("群状态不一致。");
    return { group: updated };
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    const notice = message === archiveChanged ? "群内工作已变化，请重新确认。"
      : message === archiveForbidden ? archiveForbidden : "未能确认操作结果，请重新核对并确认。";
    return { preview: await loadArchive(client, group), notice };
  }
}
