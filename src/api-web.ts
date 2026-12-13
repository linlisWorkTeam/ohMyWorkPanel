import { downloadLogs } from "./observability/logExport";
import type { NoticeTarget } from "./notifications/NoticeDetail";
import type { InboxItem } from "./notifications/inbox";
import type { Trace } from "./observability/trace";
import type { LogPage, LogSearch } from "./observability/logSearch";
import type { AlertReport, Limits, LimitEdit } from "./observability/alerts";
import type { HostMetrics, Report, RuntimeMetrics, WindowQuery } from "./observability/report";
import type { SceneHistory } from "./scene/history";
import type { SceneRoom } from "./scene/room";
import { mergeCliAdapters } from "./agents/adaptersCatalog";
import { memberInput, type AddMemberInput } from "./members/addMember";
import type { DeletionPreview } from "./groups/groupDeletion";
import { archiveChanged, archiveForbidden, type ArchivePreview } from "./groups/groupArchive";
import { modelCatalogClient } from "./members/modelCatalog";
import { modelChoiceClient } from "./members/modelChoice";
import { cliLimitsClient, cliLimitsChanged } from "./members/cliLimits";
import { checkedPanelToolInput, checkedPanelTools, panelToolsChanged, type PanelToolInput, type PanelTools } from "./members/panelTools";
import { effortClient } from "./members/effort";
import { cliChangeInput, cliSettingInput, type CliChange, type CliSetting } from "./members/memberCli";
import { workerProfiles } from "./members/workerProfile";
import { checkedGroupInput, type GroupIdentity, type GroupProfile } from "./groups/groupProfiles";
import { disabledExperienceWrites } from "./observability/experienceAccess";
// Web API layer - replaces api.ts when running in browser (non-Tauri mode).
// Uses fetch() + WebSocket instead of Tauri invoke().
import type { Waiting, WaitingInput, SendResult, Acceptance, ProjectVersion, VersionAcceptanceInput, UpdateRoadmapInput, VersionGitBinding, VersionGitPreview, GitReleaseMode, GitReleasePreview } from "./types";
import type {
  AddMemberResult, AgentGitDecision, AgentGitView, GroupRules, GroupRulesInput, GroupState, Member, MessageChannelPart, MessagePage, QueueAction, MetricsSample, PresetRole, RuntimeSettings, Message, TaskRun,
  RoadmapItem, Feature, FeatureTask, RoadmapState, RoadmapOrchestration,
  CreateRoadmapItemInput, UpdateRoadmapItemInput,
  CreateFeatureInput, UpdateFeatureInput,
  CreateFeatureTaskInput, UpdateFeatureTaskInput,
  Experience, LogEntry, LogLevel, LogQueryFilter,
  DirListing, Group, ReleaseStatus, OpsJobState, ExtensionStatus, A2aDispatchResult,
  InvitePreview,
  Goal, CreateGoalInput, GoalAcceptanceInput, GoalChangeInput,
} from "./types";
import { disabledCampaigns, isRetiredCommand, rejectRetiredCommand } from "./marketing/retired";

import { RUN_PAGE_SIZE, type RunHistory } from "./accounts/runHistory";
import { checkedProfile, type MemberProfile, type Profile } from "./accounts/profile";
import { AccountRequestError, type AccountClient, type AccountSummary } from "./accounts/accountActions";
import { checkStoredSession, expireSession, getAuthToken, onTokenChange } from "./accounts/webSession";
export { getAuthToken, setAuthToken, onUnauthorized } from "./accounts/webSession";

const API_BASE = "";
export const requiresAuth = true;

function isAuthPath(path: string): boolean {
  return path.startsWith("/api/auth/login") || path.startsWith("/api/auth/register");
}

const STATUS_HINT: Record<number, string> = {
  400: "请求无效",
  401: "登录已失效，请重新登录",
  403: "没有权限执行此操作",
  404: "请求的资源不存在",
  409: "数据冲突",
  422: "数据格式不正确",
  500: "服务器出错了",
  502: "服务暂时不可用",
  503: "服务暂时不可用",
};

function friendlyError(status: number, body: string): string {
  const detail = body.trim().slice(0, 120).replace(/\s+/g, " ");
  const hint = STATUS_HINT[status] ?? "请求失败";
  return detail ? `${hint}（${detail}）` : hint;
}

async function apiFetch<T>(
  path: string,
  options: RequestInit = {},
  pendingSession?: string,
): Promise<T> {
  const headers: Record<string, string> = {
    "Content-Type": "application/json",
    ...(options.headers as Record<string, string>),
  };
  const authenticated = pendingSession === undefined && !isAuthPath(path);
  const token = pendingSession ?? getAuthToken();
  if (token && !isAuthPath(path)) headers["Authorization"] = `Bearer ${token}`;
  const res = await fetch(`${API_BASE}${path}`, { ...options, headers });
  if (!res.ok) {
    if (res.status === 401 && authenticated) expireSession(token);
    if (path.startsWith("/api/admin/accounts/") || path.startsWith("/api/account/")) {
      throw new AccountRequestError(res.status);
    }
    if (path.endsWith("/model-catalog")) throw new Error("未能读取模型候选。");
    if (path.endsWith("/cli-limits") && res.status === 409) throw new Error(cliLimitsChanged);
    if (path.endsWith("/panel-tools") && res.status === 409) throw new Error(panelToolsChanged);
    if (path.endsWith("/archive") && res.status === 409) throw new Error(archiveChanged);
    if (path.includes("/archive") && res.status === 403) throw new Error(archiveForbidden);
    throw new Error(friendlyError(res.status, await res.text()));
  }
  const value = await res.json();
  if (path === "/api/auth/verify") checkStoredSession();
  if (authenticated && token !== getAuthToken()) throw new Error("会话已变更。");
  return value;
}

async function accountPost(path: string, body: Record<string, string | boolean>) {
  const result = await apiFetch<unknown>(path, {
    method: "POST", cache: "no-store", redirect: "error", body: JSON.stringify(body),
  });
  if (result !== null) throw new Error("账号操作返回值异常。");
  return result;
}

const profileOptions = { cache: "no-store", redirect: "error" } as const;

export const webAccounts: AccountClient = {
  runs: (offset, signal) => apiFetch<RunHistory>(`/api/account/runs?offset=${offset}&limit=${RUN_PAGE_SIZE}`, {
    cache: "no-store", redirect: "error", signal,
  }),
  profile: async () => checkedProfile(await apiFetch<Profile>("/api/account/profile", profileOptions)),
  saveProfile: async profile => checkedProfile(await apiFetch<Profile>("/api/account/profile", {
    ...profileOptions, method: "PUT", body: JSON.stringify(checkedProfile(profile)),
  })),
  profiles: async groupId => {
    const rows = await apiFetch<MemberProfile[]>(`/api/groups/${encodeURIComponent(groupId)}/account-profiles`, profileOptions);
    return rows.map(row => ({ memberId: row.memberId, ...checkedProfile(row) }));
  },
  list: () => apiFetch<AccountSummary[]>("/api/admin/accounts", { cache: "no-store", redirect: "error" }),
  leave: groupId => accountPost(`/api/groups/${encodeURIComponent(groupId)}/leave`, {}),
  close: async currentPassword => {
    const token = getAuthToken();
    const result = await accountPost("/api/account/close", { currentPassword });
    expireSession(token);
    return result;
  },
  remove: (id, username) => accountPost(`/api/admin/accounts/${encodeURIComponent(id)}/delete`, { username }),
  change: (currentPassword, newPassword) => accountPost("/api/account/password", { currentPassword, newPassword }),
  reset: (id, newPassword) => accountPost(`/api/admin/accounts/${encodeURIComponent(id)}/password`, { newPassword }),
  logout: id => accountPost(`/api/admin/accounts/${encodeURIComponent(id)}/logout`, {}),
  setEnabled: (id, enabled) => accountPost(`/api/admin/accounts/${encodeURIComponent(id)}/enabled`, { enabled }),
};

function searchLogs(query: LogSearch) {
  return apiFetch<LogPage>("/api/logs/search", {
    ...profileOptions, method: "POST", body: JSON.stringify(query),
  });
}

export const api = {
  // Auth
  register: (username: string, password: string, inviteToken: string) =>
    apiFetch<{ token: string; user_id: string; username: string; isAdmin?: boolean; is_admin?: boolean }>(
      "/api/auth/register",
      {
        method: "POST",
        body: JSON.stringify({ username, password, inviteToken }),
      },
    ),
  login: (username: string, password: string) =>
    apiFetch<{ token: string; user_id: string; username: string; isAdmin?: boolean; is_admin?: boolean }>(
      "/api/auth/login",
      {
        method: "POST",
        body: JSON.stringify({ username, password }),
      },
    ),
  verify: () =>
    apiFetch<{ sub: string; username: string; isAdmin?: boolean; is_admin?: boolean }>("/api/auth/verify"),

  // Bootstrap - shape matches Tauri invoke({ groups })
  bootstrap: async () => {
    const groups = await apiFetch<GroupState["group"][]>("/api/groups", { cache: "no-store" });
    return { groups };
  },

  // Groups
  getMemberPanelTools: async (groupId: string, memberId: string) =>
    checkedPanelTools(await apiFetch<PanelTools>(
      `/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/panel-tools`, profileOptions,
    )),
  setMemberPanelTools: async (groupId: string, memberId: string, input: PanelToolInput) =>
    checkedPanelTools(await apiFetch<PanelTools>(
      `/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/panel-tools`,
      { ...profileOptions, method: "PUT", body: JSON.stringify(checkedPanelToolInput(input)) },
    )),
  detectAgent: async (memberId: string) => {
    const result = await apiFetch<unknown>(`/api/members/${encodeURIComponent(memberId)}/detect`, {
      ...profileOptions, method: "POST",
    });
    if (result !== "ready" && result !== "unavailable") throw new Error("检测状态无效，请重新检测。");
    return result;
  },
  ...modelCatalogClient((groupId, memberId, input) =>
    apiFetch(`/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/model-catalog`, {
      ...profileOptions, method: "POST", body: JSON.stringify(input),
    })),
  ...modelChoiceClient((groupId, memberId, input) =>
    apiFetch<Member>(`/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/model-choice`, {
      ...profileOptions, method: "PUT", body: JSON.stringify(input),
    })),
  ...cliLimitsClient({
    get: (groupId, memberId) =>
      apiFetch(`/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/cli-limits`, profileOptions),
    set: (groupId, memberId, input) =>
      apiFetch(`/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/cli-limits`, {
        ...profileOptions, method: "PUT", body: JSON.stringify(input),
      }),
  }),
  ...effortClient({
    get: (groupId, memberId) =>
      apiFetch(`/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/effort`, profileOptions),
    set: (groupId, memberId, input) =>
      apiFetch(`/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/effort`, {
        ...profileOptions, method: "PUT", body: JSON.stringify(input),
      }),
  }),
  switchMemberCli: async (groupId: string, memberId: string, input: CliChange) =>
    apiFetch<Member>(`/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/cli`, {
      ...profileOptions, method: "PUT", body: JSON.stringify(cliChangeInput(input)),
    }),
  setMemberCliSetting: async (groupId: string, memberId: string, input: CliSetting) => {
    if (input.field !== "model") throw new Error("网页端只支持更改 CLI 模型。");
    return apiFetch<Member>(`/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/cli-setting`, {
      ...profileOptions, method: "PUT", body: JSON.stringify(cliSettingInput(input)),
    });
  },
  ...workerProfiles({
    list: groupId => apiFetch(`/api/groups/${encodeURIComponent(groupId)}/worker-profiles`, profileOptions),
    get: (groupId, memberId) =>
      apiFetch(`/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/profile`, profileOptions),
    update: (groupId, memberId, input) =>
      apiFetch(`/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/profile`, {
        ...profileOptions, method: "PUT", body: JSON.stringify(input),
      }),
  }),
  listGroupProfiles: () => apiFetch<GroupProfile[]>("/api/group-profiles", profileOptions),
  updateGroupProfile: async (groupId: string, input: GroupIdentity) =>
    apiFetch<GroupProfile>(`/api/groups/${encodeURIComponent(groupId)}/profile`, {
      ...profileOptions, method: "PUT", body: JSON.stringify(checkedGroupInput(input)),
    }),
  getRuntimeMetrics: () => apiFetch<RuntimeMetrics>("/api/metrics/runtime", profileOptions),
  getMonitorAlerts: () => apiFetch<AlertReport>("/api/metrics/alerts", profileOptions),
  saveMonitorLimits: (edit: LimitEdit) => apiFetch<Limits>("/api/metrics/alerts", {
    ...profileOptions, method: "PUT", body: JSON.stringify(edit),
  }),
  searchLogs,
  exportLogs: (query: LogSearch) => {
    const token = getAuthToken();
    const current = () => !!token && token === getAuthToken();
    return downloadLogs(query, async q => {
      if (!current()) throw new Error("会话已变更。");
      return searchLogs(q);
    }, current);
  },
  monitorTrace: (runId: string) => apiFetch<Trace>(`/api/metrics/runs/${encodeURIComponent(runId)}/trace`, profileOptions),
  notificationTarget: (id: string) => apiFetch<NoticeTarget>(`/api/notifications/${encodeURIComponent(id)}/target`, profileOptions),
  listNotifications: () => apiFetch<InboxItem[]>("/api/notifications", profileOptions),
  readNotifications: (ids: string[]) => apiFetch<InboxItem[]>("/api/notifications/read", {
    ...profileOptions, method: "POST", body: JSON.stringify({ ids }),
  }),
  getHostMetrics: () => apiFetch<HostMetrics>("/api/metrics/host", profileOptions),
  platformReport: (window: WindowQuery) =>
    {
      const query = new URLSearchParams(Object.entries(window).map(([key, value]) => [key, String(value)]));
      return apiFetch<Report>(`/api/metrics/runs?${query}`, profileOptions);
    },
  sceneHistory: (groupId: string, memberId: string, beforeRunId?: string) =>
    {
      const query = new URLSearchParams({ memberId });
      if (beforeRunId) query.set("beforeRunId", beforeRunId);
      return apiFetch<SceneHistory>(`/api/groups/${encodeURIComponent(groupId)}/scene/history?${query}`, profileOptions);
    },
  updateGroupScene: (groupId: string, input: SceneRoom) =>
    apiFetch<SceneRoom>(`/api/groups/${encodeURIComponent(groupId)}/scene`, {
      ...profileOptions, method: "PUT", body: JSON.stringify(input),
    }),
  getGroupState: (groupId: string) =>
    apiFetch<GroupState>(`/api/groups/${groupId}`, { cache: "no-store" }),
  markGroupRead: (groupId: string) =>
    apiFetch<{ ok: boolean }>(`/api/groups/${groupId}/read`, { method: "PUT" }),
  listPresence: () =>
    apiFetch<{ onlineUserIds: string[] }>("/api/presence"),

  listMessagesBefore: (groupId: string, beforeCreatedAt: number, beforeId: string, limit = 50) => {
    const q = new URLSearchParams({
      beforeCreatedAt: String(beforeCreatedAt),
      beforeId,
      limit: String(limit),
    });
    return apiFetch<MessagePage>(`/api/groups/${groupId}/messages?${q}`);
  },

  getMessageChannelPart: (groupId: string, messageId: string, channel: "thinking" | "artifact") =>
    apiFetch<MessageChannelPart>(
      `/api/groups/${groupId}/messages/${encodeURIComponent(messageId)}/parts/${encodeURIComponent(channel)}`,
    ),

  createGroup: (input: {
    name: string;
    workspacePath: string;
    ownerName: string;
    presetRoles?: string[];
    groupKind?: "project" | "chat";
  }) =>
    apiFetch<GroupState>("/api/groups", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  addMember: async (input: AddMemberInput) =>
    apiFetch<AddMemberResult>(`/api/groups/${encodeURIComponent(input.groupId)}/members`, {
      method: "POST",
      body: JSON.stringify(memberInput(input, "web")),
    }),

  listJoinableUsers: (groupId: string) =>
    apiFetch<{ id: string; username: string }[]>(
      `/api/users/joinable?groupId=${encodeURIComponent(groupId)}`,
    ),

  getInvitePreview: async (token: string) => {
    const res = await fetch(`${API_BASE}/api/invites/${encodeURIComponent(token)}`, { cache: "no-store", redirect: "error" });
    if (!res.ok) throw new Error("无法预览邀请，请检查邀请码。");
    return res.json() as Promise<InvitePreview>;
  },

  acceptInvite: (token: string, pendingSession?: string) =>
    apiFetch<Member>(`/api/invites/${encodeURIComponent(token)}/accept`, {
      method: "POST",
      body: "{}",
    }, pendingSession),

  revokeInvite: (groupId: string, memberId: string) =>
    apiFetch<{ revoked: boolean }>(
      `/api/groups/${encodeURIComponent(groupId)}/members/${encodeURIComponent(memberId)}/revoke-invite`,
      { method: "POST" },
    ),

  previewGroupDeletion: (groupId: string) =>
    apiFetch<DeletionPreview>(`/api/groups/${encodeURIComponent(groupId)}/deletion-preview`, profileOptions),
  deleteProjectGroup: (groupId: string, name: string, confirmation: string) =>
    apiFetch<{ groupId: string }>(`/api/groups/${encodeURIComponent(groupId)}`, {
      ...profileOptions, method: "DELETE", body: JSON.stringify({ name, confirmation }),
    }),
  previewGroupArchive: (groupId: string, archived: boolean) =>
    apiFetch<ArchivePreview>(`/api/groups/${encodeURIComponent(groupId)}/archive-preview?archived=${archived}`, profileOptions),
  applyGroupArchive: (groupId: string, archived: boolean, confirmation: string | null) =>
    apiFetch<Group>(`/api/groups/${encodeURIComponent(groupId)}/archive`, {
      ...profileOptions, method: "PUT", body: JSON.stringify({ archived, confirmation }),
    }),
  setGroupArchived: (groupId: string, archived: boolean) =>
    apiFetch<Group>(`/api/groups/${groupId}/archive`, {
      method: "PUT",
      body: JSON.stringify({ archived }),
    }),

  updateMemberModel: (memberId: string, model: string | null) =>
    apiFetch<Member>(`/api/members/${memberId}/model`, {
      method: "PUT",
      body: JSON.stringify({ model }),
    }),

  removeMember: (groupId: string, memberId: string) =>
    apiFetch<void>(`/api/groups/${groupId}/members/${memberId}`, {
      method: "DELETE",
    }),

  purgeMember: (groupId: string, memberId: string) =>
    apiFetch<void>(`/api/groups/${groupId}/members/${memberId}/purge`, {
      method: "DELETE",
    }),

  setAdmin: (groupId: string, memberId: string | null) =>
    apiFetch<GroupState>(`/api/groups/${groupId}/admin`, {
      method: "PUT",
      body: JSON.stringify({ memberId }),
    }),

  listWaitingRequests: (groupId: string) =>
    apiFetch<Waiting[]>(`/api/groups/${encodeURIComponent(groupId)}/waiting-requests`),
  saveWaitingRequest: (groupId: string, input: WaitingInput) =>
    apiFetch<Waiting>(`/api/groups/${encodeURIComponent(groupId)}/waiting-requests`, {
      method: "POST", body: JSON.stringify(input),
    }),
  removeWaitingRequest: (groupId: string, id: string) =>
    apiFetch<null>(`/api/groups/${encodeURIComponent(groupId)}/waiting-requests/${encodeURIComponent(id)}`, { method: "DELETE" }),
  sendWaitingRequest: (groupId: string, id: string, versionId: string) =>
    apiFetch<SendResult>(`/api/groups/${encodeURIComponent(groupId)}/waiting-requests/${encodeURIComponent(id)}/send`, {
      method: "POST", body: JSON.stringify({ versionId }),
    }),
  sendMessage: (
    groupId: string,
    senderMemberId: string,
    content: string,
    mentionMemberIds: string[],
  ) =>
    isRetiredCommand(content) ? rejectRetiredCommand() :
    apiFetch<{ message: Message; runIds: string[] }>("/api/messages", {
      method: "POST",
      body: JSON.stringify({ groupId, senderMemberId, content, mentionMemberIds }),
    }),

  ...disabledCampaigns,
  getRunDelivery: (runId: string) =>
    apiFetch<import("./types").RunDelivery>(`/api/runs/${encodeURIComponent(runId)}/delivery`, { method: "GET" }),

  listAgentGitActions: (groupId: string) =>
    apiFetch<AgentGitView>(`/api/groups/${encodeURIComponent(groupId)}/git-actions`, { method: "GET" }),
  decideAgentGitAction: (groupId: string, id: string, decision: AgentGitDecision) =>
    apiFetch<AgentGitView>(`/api/groups/${encodeURIComponent(groupId)}/git-actions/${encodeURIComponent(id)}`, {
      method: "POST", body: JSON.stringify({ decision }),
    }),
  queueAction: (input: QueueAction) =>
    apiFetch<string | null>(`/api/groups/${encodeURIComponent(input.groupId)}/queue`, {
      method: "POST",
      body: JSON.stringify(input),
    }),

  cancelRun: (runId: string) =>
    apiFetch<void>(`/api/runs/${runId}/cancel`, { method: "POST" }),

  retryRun: (runId: string) =>
    apiFetch<string>(`/api/runs/${runId}/retry`, { method: "POST" }),

  setRunReview: (runId: string, decision: "approved" | "rejected") =>
    apiFetch<void>(`/api/runs/${runId}/review`, { method: "POST", body: JSON.stringify({ decision }) }),

  voteMessage: (messageId: string, memberId: string, vote: "up" | "down" | null) =>
    apiFetch<import("./types").MessageFeedback>(`/api/messages/${messageId}/vote`, {
      method: "POST",
      body: JSON.stringify({ memberId, vote: vote ?? null }),
    }),
  getMessageFeedback: (messageId: string, memberId: string) =>
    apiFetch<import("./types").MessageFeedback>(`/api/messages/${messageId}/feedback?member_id=${encodeURIComponent(memberId)}`),

  getRunPhases: (runId: string) =>
    apiFetch<import("./types").RunPhaseEntry[]>(`/api/runs/${runId}/phases`),

  getSettings: () => apiFetch<RuntimeSettings>("/api/settings"),
  getAgentModels: () =>
    apiFetch<{
      adapters: Record<string, string[]>;
      cursorSource?: string;
      cursorSyncedAt?: number | null;
      todos?: string[];
    }>("/api/agent-models"),
  listCliAdapters: () =>
    apiFetch<{ id: string; displayName: string; source?: string }[]>("/api/adapters").then(mergeCliAdapters),
  refreshAgentModels: () =>
    apiFetch<{
      adapters: Record<string, string[]>;
      cursorSource?: string;
      cursorSyncedAt?: number | null;
      todos?: string[];
    }>("/api/agent-models/refresh", { method: "POST" }),
  getMetricsLatest: () => apiFetch<MetricsSample>("/api/metrics/latest"),
  listActiveRuns: (groupId: string) =>
    apiFetch<TaskRun[]>(`/api/groups/${groupId}/runs/active`),

  updateSettings: (settings: RuntimeSettings) =>
    apiFetch<RuntimeSettings>("/api/settings", {
      method: "PUT",
      body: JSON.stringify(settings),
    }),

  ocrImage: (imagePath: string) =>
    apiFetch<string>("/api/ocr", {
      method: "POST",
      body: JSON.stringify({ imagePath }),
    }),

  ocrImageBase64: (base64Data: string) =>
    apiFetch<string>("/api/ocr/base64", {
      method: "POST",
      body: JSON.stringify({ base64Data }),
    }),

  getPresetRoles: () => apiFetch<PresetRole[]>("/api/preset-roles"),

  // PM: Roadmap Items
  listRoadmapItems: (groupId: string) =>
    apiFetch<RoadmapItem[]>(`/api/groups/${groupId}/roadmap`),
  createRoadmapItem: (input: CreateRoadmapItemInput) =>
    apiFetch<RoadmapItem>("/api/roadmap-items", {
      method: "POST",
      body: JSON.stringify(input),
    }),
  updateRoadmapItem: (id: string, input: UpdateRoadmapItemInput) =>
    apiFetch<RoadmapItem>(`/api/roadmap-items/${id}`, {
      method: "PUT",
      body: JSON.stringify(input),
    }),
  deleteRoadmapItem: (id: string) =>
    apiFetch<void>(`/api/roadmap-items/${id}`, { method: "DELETE" }),

  // PM: Features
  listFeatures: (groupId: string) =>
    apiFetch<Feature[]>(`/api/groups/${groupId}/features`),
  createFeature: (input: CreateFeatureInput) =>
    apiFetch<Feature>("/api/features", {
      method: "POST",
      body: JSON.stringify(input),
    }),
  updateFeature: (id: string, input: UpdateFeatureInput) =>
    apiFetch<Feature>(`/api/features/${id}`, {
      method: "PUT",
      body: JSON.stringify(input),
    }),
  deleteFeature: (id: string) =>
    apiFetch<void>(`/api/features/${id}`, { method: "DELETE" }),

  // PM: Feature Tasks
  listFeatureTasks: (featureId: string) =>
    apiFetch<FeatureTask[]>(`/api/features/${featureId}/tasks`),
  createFeatureTask: (input: CreateFeatureTaskInput) =>
    apiFetch<FeatureTask>("/api/feature-tasks", {
      method: "POST",
      body: JSON.stringify(input),
    }),
  updateFeatureTask: (id: string, input: UpdateFeatureTaskInput) =>
    apiFetch<FeatureTask>(`/api/feature-tasks/${id}`, {
      method: "PUT",
      body: JSON.stringify(input),
    }),
  deleteFeatureTask: (id: string) =>
    apiFetch<void>(`/api/feature-tasks/${id}`, { method: "DELETE" }),

  // PM: Aggregated State
  getRoadmapState: (groupId: string) =>
    apiFetch<RoadmapState>(`/api/groups/${groupId}/roadmap-state`),

  listRoadmapOrchestrations: (groupId: string) =>
    apiFetch<RoadmapOrchestration[]>(`/api/groups/${groupId}/roadmap-orchestrations`),
  startRoadmapItem: (id: string) =>
    apiFetch<RoadmapOrchestration>(`/api/roadmap-items/${id}/start`, { method: "POST" }),
  pauseRoadmapOrchestration: (id: string) =>
    apiFetch<RoadmapOrchestration>(`/api/roadmap-orchestrations/${id}/pause`, { method: "POST" }),
  resumeRoadmapOrchestration: (id: string) =>
    apiFetch<RoadmapOrchestration>(`/api/roadmap-orchestrations/${id}/resume`, { method: "POST" }),
  cancelRoadmapOrchestration: (id: string) =>
    apiFetch<RoadmapOrchestration>(`/api/roadmap-orchestrations/${id}/cancel`, { method: "POST" }),

  ...disabledExperienceWrites,
  queryExperiences: (groupId: string, query?: string, limit?: number) =>
    apiFetch<Experience[]>(
      `/api/experiences?groupId=${encodeURIComponent(groupId)}&query=${encodeURIComponent(query ?? "")}&limit=${limit ?? 20}`,
    ),

  // Logs
  listLogs: (filter: LogQueryFilter = {}) => {
    const params = new URLSearchParams();
    if (filter.limit != null) params.set("limit", String(filter.limit));
    if (filter.offset != null) params.set("offset", String(filter.offset));
    if (filter.level) params.set("level", filter.level);
    if (filter.source) params.set("source", filter.source);
    if (filter.since != null) params.set("since", String(filter.since));
    const qs = params.toString();
    return apiFetch<LogEntry[]>(`/api/logs${qs ? `?${qs}` : ""}`);
  },
  countLogs: (level?: LogLevel, source?: string) => {
    const params = new URLSearchParams();
    if (level) params.set("level", level);
    if (source) params.set("source", source);
    const qs = params.toString();
    return apiFetch<{ count: number }>(`/api/logs/count${qs ? `?${qs}` : ""}`);
  },
  clearLogs: () => apiFetch<void>("/api/logs", { method: "DELETE" }),

  listServerDir: (path: string) =>
    apiFetch<DirListing>(`/api/fs/list?path=${encodeURIComponent(path || "/")}`),
  createServerDir: (parent: string, name: string) =>
    apiFetch<{ path: string }>("/api/fs/mkdir", {
      method: "POST",
      body: JSON.stringify({ parent, name }),
    }),

  listGroupExtensions: (groupId: string) =>
    apiFetch<ExtensionStatus[]>(`/api/groups/${groupId}/extensions`),
  setExtensionEnabled: (groupId: string, extId: string, enabled: boolean) =>
    apiFetch<ExtensionStatus>(`/api/groups/${groupId}/extensions/${encodeURIComponent(extId)}`, {
      method: "PUT",
      body: JSON.stringify({ enabled }),
    }),
  setPanelliveEnabled: (groupId: string, enabled: boolean) =>
    apiFetch<ExtensionStatus>(`/api/groups/${groupId}/extensions/panellive`, {
      method: "PUT",
      body: JSON.stringify({ enabled }),
    }),
  dispatchA2a: (envelope: {
    skill: string;
    groupId: string;
    sessionId?: string;
    payload?: unknown;
    source?: string;
    target?: string;
  }) =>
    apiFetch<A2aDispatchResult>("/api/a2a/dispatch", {
      method: "POST",
      body: JSON.stringify(envelope),
    }),

  acceptVersionSuggestion: (groupId: string, runId: string) =>
    apiFetch<ProjectVersion>(`/api/groups/${encodeURIComponent(groupId)}/version-suggestions/${encodeURIComponent(runId)}/accept`, { method: "POST" }),
  previewVersionGit: (versionId: string, kind: VersionGitBinding["kind"], value: string) =>
    apiFetch<VersionGitPreview>(`/api/project-versions/${encodeURIComponent(versionId)}/git/preview`, {
      method: "POST", body: JSON.stringify({ kind, value }),
    }),
  setVersionGit: (versionId: string, binding: VersionGitPreview | null) =>
    apiFetch<ProjectVersion>(`/api/project-versions/${encodeURIComponent(versionId)}/git`, {
      method: "POST", body: JSON.stringify({ binding }),
    }),
  previewGitRelease: (versionId: string, mode: GitReleaseMode) =>
    apiFetch<GitReleasePreview>(`/api/project-versions/${encodeURIComponent(versionId)}/git-release/preview`, {
      method: "POST", body: JSON.stringify({ mode }),
    }),
  confirmGitRelease: (versionId: string, previewId: string) =>
    apiFetch<ProjectVersion>(`/api/project-versions/${encodeURIComponent(versionId)}/git-release/confirm`, {
      method: "POST", body: JSON.stringify({ previewId }),
    }),
  recoverGitRelease: (versionId: string) =>
    apiFetch<ProjectVersion>(`/api/project-versions/${encodeURIComponent(versionId)}/git-release/recover`, {
      method: "POST", body: JSON.stringify({}),
    }),
  decideVersionAcceptance: (versionId: string, input: VersionAcceptanceInput) =>
    apiFetch<Acceptance>(`/api/project-versions/${encodeURIComponent(versionId)}/acceptance`, {
      method: "POST", body: JSON.stringify(input),
    }),
  selectCurrentVersion: (groupId: string, versionId: string) =>
    apiFetch<import("./types").ProjectVersion>(`/api/groups/${encodeURIComponent(groupId)}/versions/${encodeURIComponent(versionId)}/select`, { method: "POST" }),
  getVersionBoard: (groupId: string) =>
    apiFetch<import("./types").VersionBoard>(`/api/groups/${groupId}/version-board`),
  createProjectVersion: (input: {
    groupId: string;
    name?: string;
    what?: string;
    who?: string;
    how?: string;
    oneLiner?: string;
    requesterMemberId?: string;
    mode?: "create" | "import";
  }) =>
    apiFetch<import("./types").ProjectVersion>("/api/project-versions", {
      method: "POST",
      body: JSON.stringify(input),
    }),
  updateVersionRoadmap: (
    versionId: string,
    input: UpdateRoadmapInput,
  ) =>
    apiFetch<import("./types").ProjectVersion>(`/api/project-versions/${versionId}/roadmap`, {
      method: "PUT",
      body: JSON.stringify(input),
    }),
  startVersionAsk: (versionId: string, senderMemberId: string) =>
    apiFetch<{ version: import("./types").ProjectVersion; runId: string }>(
      `/api/project-versions/${versionId}/ask`,
      { method: "POST", body: JSON.stringify({ senderMemberId }) },
    ),
  cancelVersionAsk: (versionId: string) =>
    apiFetch<import("./types").ProjectVersion>(`/api/project-versions/${versionId}/ask/cancel`, {
      method: "POST",
      body: "{}",
    }),
  approveVersionWaves: (versionId: string, waves?: { title: string }[]) =>
    apiFetch<{ version: import("./types").ProjectVersion; waves: import("./types").Wave[] }>(
      `/api/project-versions/${versionId}/waves/approve`,
      { method: "POST", body: JSON.stringify({ waves: waves ?? [] }) },
    ),
  playWave: (waveId: string, senderMemberId: string) =>
    apiFetch<{ wave: import("./types").Wave; runId: string }>(`/api/waves/${waveId}/play`, {
      method: "POST",
      body: JSON.stringify({ senderMemberId }),
    }),
  pauseWave: (waveId: string) =>
    apiFetch<import("./types").Wave>(`/api/waves/${waveId}/pause`, { method: "POST", body: "{}" }),
  advanceWave: (waveId: string) =>
    apiFetch<import("./types").Wave>(`/api/waves/${waveId}/advance`, { method: "POST", body: "{}" }),
  playVersion: (versionId: string, senderMemberId: string) =>
    apiFetch<{ wave: import("./types").Wave | null; runId?: string; status?: string }>(
      `/api/project-versions/${versionId}/play`,
      { method: "POST", body: JSON.stringify({ senderMemberId }) },
    ),
  pauseVersion: (versionId: string) =>
    apiFetch<{ ok: boolean }>(`/api/project-versions/${versionId}/pause`, {
      method: "POST",
      body: "{}",
    }),
  releaseVersion: (versionId: string, gitTag?: string) =>
    apiFetch<import("./types").ProjectVersion>(`/api/project-versions/${versionId}/release`, {
      method: "POST",
      body: JSON.stringify({ gitTag }),
    }),
  updateGroupWorkspace: (groupId: string, workspacePath: string) =>
    apiFetch<Group>(`/api/groups/${groupId}/workspace`, {
      method: "PUT",
      body: JSON.stringify({ workspacePath }),
    }),
  updateMemberWorkspace: (memberId: string, workspacePath: string) =>
    apiFetch<Member>(`/api/members/${memberId}/workspace`, {
      method: "PUT",
      body: JSON.stringify({ workspacePath }),
    }),
  getGroupRules: (groupId: string) =>
    apiFetch<GroupRules>(`/api/groups/${encodeURIComponent(groupId)}/rules`, { method: "GET" }),
  setGroupRules: (input: GroupRulesInput) =>
    apiFetch<GroupRules>(`/api/groups/${encodeURIComponent(input.groupId)}/rules`, {
      method: "POST", body: JSON.stringify(input),
    }),
  getGroupAnnouncement: (groupId: string) =>
    apiFetch<Group>(`/api/groups/${groupId}/announcement`).then((r) => ({
      ...(r as unknown as Group),
      id: groupId,
      announcement: (r as { announcement?: string }).announcement ?? "",
    })),
  setGroupAnnouncement: (groupId: string, announcement: string) =>
    apiFetch<Group>(`/api/groups/${groupId}/announcement`, {
      method: "PUT",
      body: JSON.stringify({ announcement }),
    }),
  opsReleaseStatus: () => apiFetch<ReleaseStatus>("/api/ops/release-status"),
  opsJob: () => apiFetch<OpsJobState>("/api/ops/job"),
  opsRunTestGate: () => apiFetch<void>("/api/ops/test-gate", { method: "POST" }),
  opsDeployCanary: () => apiFetch<void>("/api/ops/deploy-canary", { method: "POST" }),

  // Agent 配置：一键导入 / 导出 / 自检 / 安装（仅管理员；脱敏展示）
  agentConfigStatus: () => apiFetch<AgentEnvStatus>("/api/agent-config/status"),
  agentConfigExport: (includeSecrets: boolean) =>
    apiFetch<AgentConfigBundle>("/api/agent-config/export", {
      method: "POST",
      body: JSON.stringify({ includeSecrets }),
    }),
  agentConfigImport: (bundle: Partial<AgentConfigBundle>, autoInstall: boolean, overwrite = true) =>
    apiFetch<ImportReport>("/api/agent-config/import", {
      method: "POST",
      body: JSON.stringify({ bundle, autoInstall, overwrite }),
    }),
  agentConfigInstall: (cli: string) =>
    apiFetch<{ cli: string; ok: boolean; detail: string }>(
      `/api/agent-config/install/${encodeURIComponent(cli)}`,
      { method: "POST" },
    ),

  // === 群组级 Goal（P3 自治循环） ===
  listGoals: (groupId: string) =>
    apiFetch<Goal[]>(`/api/groups/${encodeURIComponent(groupId)}/goals`),
  getGoal: (goalId: string) =>
    apiFetch<Goal | null>(`/api/goals/${encodeURIComponent(goalId)}`),
  createGoal: (input: CreateGoalInput) =>
    apiFetch<Goal>(`/api/groups/${encodeURIComponent(input.groupId)}/goals`, {
      method: "POST",
      body: JSON.stringify(input),
    }),
  startGoal: (goalId: string) =>
    apiFetch<Goal>(`/api/goals/${encodeURIComponent(goalId)}/start`, { method: "POST" }),
  pauseGoal: (goalId: string) =>
    apiFetch<Goal>(`/api/goals/${encodeURIComponent(goalId)}/pause`, { method: "POST" }),
  approveGoal: (goalId: string) =>
    apiFetch<Goal>(`/api/goals/${encodeURIComponent(goalId)}/approve`, { method: "POST" }),
  decideGoalChange: (input: GoalChangeInput) =>
    apiFetch<Goal>(`/api/goals/${encodeURIComponent(input.goalId)}/change`, {
      method: "POST", body: JSON.stringify(input),
    }),
  decideGoalAcceptance: (input: GoalAcceptanceInput) =>
    apiFetch<Goal>(`/api/goals/${encodeURIComponent(input.goalId)}/acceptance`, {
      method: "POST", body: JSON.stringify(input),
    }),
  abortGoal: (goalId: string) =>
    apiFetch<Goal>(`/api/goals/${encodeURIComponent(goalId)}/abort`, { method: "POST" }),
  advanceGoal: (goalId: string) =>
    apiFetch<Goal>(`/api/goals/${encodeURIComponent(goalId)}/advance`, { method: "POST" }),
  setGoalAutoAdvance: (goalId: string, enabled: boolean) =>
    apiFetch<Goal>(`/api/goals/${encodeURIComponent(goalId)}/auto-advance`, {
      method: "POST",
      body: JSON.stringify({ enabled }),
    }),

  // WebSocket - replaces Tauri listen()
  connectWS: (onMessage: (data: string) => void) => {
    const token = getAuthToken();
    if (!token) throw new Error("请先登录。");
    const url = new URL("/ws", location.href);
    url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
    url.searchParams.set("token", token);
    const ws = new WebSocket(url.href);
    const detach = onTokenChange(() => ws.close());
    ws.onmessage = event => { if (getAuthToken() === token) onMessage(event.data); };
    ws.onclose = event => {
      detach();
      if (event.code === 4001) expireSession(token);
    };
    ws.onerror = () => console.error("WebSocket error");
    return ws;
  },
};

// ==== Agent 配置类型 ====

export interface AgentConfigBundle {
  schemaVersion?: number;
  exportedAt?: number | null;
  exportedBy?: string | null;
  source?: string | null;
  codex: { enabled?: boolean; baseUrl?: string | null; model?: string | null; apiKey?: string | null; authMode?: string | null };
  claude: { enabled?: boolean; baseUrl?: string | null; authToken?: string | null; model?: string | null };
  cursor: { enabled?: boolean; executable?: string | null; model?: string | null; cliConfig?: unknown; mcp?: unknown };
  opencode: { enabled?: boolean; model?: string | null; apiKey?: string | null };
  files?: Record<string, unknown>;
  agents?: { adapter: string; displayName?: string; memberId?: string; model?: string | null; apiKey?: string | null; executable?: string | null }[];
  autoInstall?: string[];
}

export interface CliPresence {
  cli: string;
  present: boolean;
  path?: string | null;
  label: string;
}

export interface AgentEnvStatus {
  nodePath?: string | null;
  shimUp: boolean;
  shimPort: number;
  clis: CliPresence[];
  codexKeySet: boolean;
  claudeSettingsPresent: boolean;
  cursorConfigPresent: boolean;
  bundleImportedAt?: number | null;
  autoApply: boolean;
  effective: AgentConfigBundle;
}

export interface ImportStep {
  name: string;
  status: "ok" | "warn" | "err";
  detail: string;
}

export interface ImportReport {
  ok: boolean;
  steps: ImportStep[];
  installed: string[];
  missing: string[];
  warnings: string[];
}
