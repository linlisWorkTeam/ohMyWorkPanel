import type { Member, Message, TaskRun } from "../../types";
import { THEMES, type ThemeId } from "../../theme";

export type ReplayMember = Pick<Member, "id" | "kind" | "displayName" | "avatarColor"> & Partial<Pick<Member, "roleDescription" | "adapter">>;
export type ReplayMessage = Pick<Message, "id" | "senderMemberId" | "parentRunId" | "content" | "status" | "createdAt">;
export type ReplayRun = Omit<TaskRun, "groupId">;
export type ReplayRunEvent = { id: string; runId: string; kind: string; payload: string; createdAt: number; seq: number | null };
export type ReplayAttachment = { id: string; messageId: string; fileName: string; mimeType: string; size: number; createdAt: number };
export type ReplayData = {
  format: "ohmyworkpanel.replay";
  version: 1;
  provenance: "workpanel-export" | "public-reconstruction";
  exportedAt: number;
  theme: ThemeId;
  layout?: "workbench" | "classic";
  light?: boolean;
  group: { id: string; name: string };
  viewerMemberId: string | null;
  members: ReplayMember[];
  messages: ReplayMessage[];
  runs: ReplayRun[];
  runEvents: ReplayRunEvent[];
  attachments: ReplayAttachment[];
};

const runStates = ["queued", "running", "awaiting_review", "changes_requested", "completed", "failed", "cancelled", "interrupted"];
const record = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const str = (v: unknown): v is string => typeof v === "string";
const nonempty = (v: unknown): v is string => str(v) && v.length > 0;
const nullableString = (v: unknown) => v === null || str(v);
const timestamp = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v) && v >= 0 && v <= 8.64e15;
const nullableTime = (v: unknown) => v === null || timestamp(v);
const has = (list: string[], v: unknown) => str(v) && list.includes(v);

function rows(value: unknown, name: string, valid: (v: Record<string, unknown>) => boolean) {
  if (!Array.isArray(value)) throw new Error(`${name} 应为数组。`);
  const ids = new Set<string>();
  for (const row of value) {
    if (!record(row) || !nonempty(row.id) || ids.has(row.id) || !valid(row)) {
      throw new Error(`${name} 包含无效或重复的记录。`);
    }
    ids.add(row.id);
  }
  return ids;
}

export function validateReplay(value: unknown): ReplayData {
  if (!record(value) || value.format !== "ohmyworkpanel.replay" || value.version !== 1) {
    throw new Error("需要 WorkPanel 导出的 .wpreplay.json（格式 v1）。");
  }
  if (!has(["workpanel-export", "public-reconstruction"], value.provenance) ||
      !timestamp(value.exportedAt) || !THEMES.some((theme) => theme.id === value.theme) ||
      !record(value.group) || !nonempty(value.group.id) || !str(value.group.name) ||
      !nullableString(value.viewerMemberId) ||
      (value.layout !== undefined && !has(["workbench", "classic"], value.layout)) ||
      (value.light !== undefined && typeof value.light !== "boolean")) {
    throw new Error("回放头部信息无效。");
  }
  rows(value.members, "成员", (r) => has(["user", "agent", "chatbot"], r.kind) &&
    str(r.displayName) && str(r.avatarColor) && (r.roleDescription === undefined || str(r.roleDescription)) &&
    (r.adapter === undefined || nullableString(r.adapter)));
  const messages = rows(value.messages, "消息", (r) => nonempty(r.senderMemberId) &&
    nullableString(r.parentRunId) && str(r.content) && nonempty(r.status) && timestamp(r.createdAt));
  const runs = rows(value.runs, "运行", (r) => nonempty(r.rootMessageId) && nonempty(r.agentMemberId) &&
    nullableString(r.parentRunId) && timestamp(r.depth) && has(runStates, r.status) &&
    nullableString(r.outputMessageId) && nullableString(r.errorMessage) &&
    (r.reviewStatus === null || has(["pending", "approved", "rejected"], r.reviewStatus)) &&
    nullableString(r.reviewerMemberId) && timestamp(r.createdAt) &&
    nullableTime(r.startedAt) && nullableTime(r.completedAt) &&
    nullableString(r.phase) && nullableTime(r.phaseUpdatedAt));
  rows(value.runEvents, "运行事件", (r) => str(r.runId) && runs.has(r.runId) &&
    nonempty(r.kind) && str(r.payload) && timestamp(r.createdAt) && nullableTime(r.seq));
  rows(value.attachments, "附件", (r) => str(r.messageId) && messages.has(r.messageId) &&
    str(r.fileName) && str(r.mimeType) && timestamp(r.size) && timestamp(r.createdAt));
  return value as unknown as ReplayData;
}
