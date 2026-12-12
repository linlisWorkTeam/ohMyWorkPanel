export type OhMyBotDraft = { displayName: string; avatar: string; persona: string };

export type OhMyBotProfile = OhMyBotDraft & {
  botId: string;
  actorId: string;
  groups: { id: string; name: string }[];
};

export type OhMyBotReceipt = {
  botId: string;
  actorId: string;
  groupId: string;
  requestId: string;
  displayName: string;
  createdAt: number;
  message: string;
};

export type OhMyBotGroupReceipt = OhMyBotReceipt & { groupName: string; agentId: string };

export type OhMyBotEvaluationReceipt = OhMyBotReceipt & {
  runId: string;
  agentId: string;
  status: "queued" | "running" | "completed" | "failed" | "cancelled";
  output: string | null;
  error: string | null;
};

export function matchesBotRequest(
  receipt: OhMyBotReceipt,
  profile: Pick<OhMyBotProfile, "botId" | "actorId">,
  requestId: string,
  groupId: string,
): boolean {
  return Boolean(receipt && receipt.botId === profile.botId && receipt.actorId === profile.actorId &&
    receipt.requestId === requestId && receipt.groupId === groupId);
}

export function isSameEvaluation(expected: OhMyBotEvaluationReceipt, actual: OhMyBotEvaluationReceipt): boolean {
  return matchesBotRequest(actual, expected, expected.requestId, expected.groupId) &&
    actual.runId === expected.runId && actual.agentId === expected.agentId &&
    ["queued", "running", "completed", "failed", "cancelled"].includes(actual.status);
}

export function normalizeBotDraft(draft: OhMyBotDraft): OhMyBotDraft {
  return { displayName: draft.displayName.trim(), avatar: draft.avatar.trim(), persona: draft.persona.trim() };
}

export function validateBotDraft({ displayName, avatar, persona }: OhMyBotDraft): string | null {
  if (!displayName || [...displayName].length > 40) return "显示名称须为 1–40 个字符。";
  if (!avatar || [...avatar].length > 8) return "头像须为 1–8 个字符，可使用表情或缩写。";
  if ([...persona].length > 1000) return "角色说明不能超过 1000 个字符。";
  return null;
}

type ProbeTransport = {
  sendOhMyBotProbe: (groupId: string, requestId: string) => Promise<OhMyBotReceipt>;
  readOhMyBotReceipt: (groupId: string, requestId: string) => Promise<OhMyBotReceipt>;
};

export async function verifyOhMyBotProbe(
  transport: ProbeTransport,
  profile: Pick<OhMyBotProfile, "botId" | "actorId">,
  groupId: string,
  requestId: string,
): Promise<OhMyBotReceipt> {
  const posted = await transport.sendOhMyBotProbe(groupId, requestId);
  const readback = await transport.readOhMyBotReceipt(groupId, requestId);
  if (
    !posted || !readback ||
    typeof posted.displayName !== "string" || !posted.displayName ||
    typeof posted.message !== "string" || !posted.message ||
    !Number.isSafeInteger(posted.createdAt) ||
    posted.botId !== profile.botId || posted.actorId !== profile.actorId ||
    posted.groupId !== groupId || posted.requestId !== requestId ||
    posted.botId !== readback.botId || posted.actorId !== readback.actorId ||
    posted.groupId !== readback.groupId || posted.requestId !== readback.requestId ||
    posted.displayName !== readback.displayName || posted.message !== readback.message ||
    posted.createdAt !== readback.createdAt
  ) {
    throw new Error("读回的回执与测试请求不一致，通道未验证。");
  }
  return readback;
}
