import type { Member, VersionBoard } from "../types";

export function currentVersion(board: VersionBoard, groupId: string) {
  if (board.conflictVersionIds?.length || !board.activeVersionId) return null;
  return board.versions.find(v => v.groupId === groupId && v.id === board.activeVersionId &&
    v.status !== "released" && v.releasedAt == null) ?? null;
}

// Platform administrators may manage a project without being a member of it.
// Dispatching an Ask or Wave always requires their own active identity.
export function versionActor(members: Member[], userId: string | undefined) {
  if (!userId) return null;
  return members.find(member =>
    member.kind === "user" && member.isActive && member.authUserId === userId,
  )?.id ?? null;
}

export function versionSendError(reason: unknown) {
  const text = reason instanceof Error ? reason.message : String(reason);
  if (text.includes("当前项目没有活动版本")) return "当前项目没有活动版本，请先创建新版本，再发送需求。";
  if (text.includes("当前项目存在多个未发布版本")) return "当前项目存在多个未发布版本，请先选择一个当前版本。";
  return null;
}
