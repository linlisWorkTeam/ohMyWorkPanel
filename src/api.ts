import type { NoticeTarget } from "./notifications/NoticeDetail";
import type { InboxItem } from "./notifications/inbox";
import type { Trace } from "./observability/trace";
import type { LogPage, LogSearch } from "./observability/logSearch";
import type { AlertReport, Limits, LimitEdit } from "./observability/alerts";
import type { HostMetrics, Report, RuntimeMetrics, WindowQuery } from "./observability/report";
import type { SceneHistory } from "./scene/history";
import type { SceneRoom } from "./scene/room";
import { memberInput, type AddMemberInput } from "./members/addMember";
import type { DeletionPreview } from "./groups/groupDeletion";
import type { ArchivePreview } from "./groups/groupArchive";
import { checkedGroupInput, type GroupIdentity, type GroupProfile } from "./groups/groupProfiles";
import { disabledExperienceWrites } from "./observability/experienceAccess";
import { invoke } from "@tauri-apps/api/core";
import { desktopModelCatalog } from "./members/modelCatalog";
import { desktopModelChoice } from "./members/modelChoice";
import { desktopCliLimits } from "./members/cliLimits";
import { desktopPanelTools } from "./members/panelTools";
import { desktopEffort } from "./members/effort";
import { desktopMemberCli } from "./members/memberCli";
import { desktopWorkerProfiles } from "./members/workerProfile";
import type { Waiting, WaitingInput, SendResult, Acceptance, ProjectVersion, VersionAcceptanceInput, UpdateRoadmapInput, VersionGitBinding, VersionGitPreview, GitReleaseMode, GitReleasePreview } from "./types";
import type {
  AddMemberResult, AgentGitDecision, AgentGitView, GroupRules, GroupRulesInput, GroupState, Member, MessageChannelPart, MessagePage, QueueAction, PresetRole, RuntimeSettings,
  RoadmapItem, Feature, FeatureTask, RoadmapState,
  CreateRoadmapItemInput, UpdateRoadmapItemInput,
  CreateFeatureInput, UpdateFeatureInput,
  CreateFeatureTaskInput, UpdateFeatureTaskInput,
  Experience, LogEntry, LogLevel, LogQueryFilter,
  DirListing, Group, ReleaseStatus, OpsJobState, InvitePreview,
  Goal, CreateGoalInput, GoalAcceptanceInput, GoalChangeInput,
} from "./types";
import { disabledCampaigns, isRetiredCommand, rejectRetiredCommand } from "./marketing/retired";

/** Desktop/Tauri builds do not require JWT login. */
export const requiresAuth = false;
export const webAccounts: import("./accounts/accountActions").AccountClient | null = null;
export function setAuthToken(_token: string | null) {}
export function getAuthToken(): string | null {
  return null;
}
export function onUnauthorized(_listener: () => void): () => void {
  return () => {};
}

export const api = {
  ...desktopWorkerProfiles(invoke),
  ...desktopMemberCli(invoke),
  ...desktopEffort(invoke),
  ...desktopModelCatalog(invoke),
  ...desktopModelChoice(invoke),
  ...desktopCliLimits(invoke),
  ...desktopPanelTools(invoke),
  listGroupProfiles: () => invoke<GroupProfile[]>("list_group_profiles_cmd"),
  updateGroupProfile: async (groupId: string, input: GroupIdentity) =>
    invoke<GroupProfile>("update_group_profile_cmd", { groupId, ...checkedGroupInput(input) }),
  login: (_username: string, _password: string) =>
    Promise.reject(new Error("Desktop mode does not use web login")) as Promise<{ token: string; user_id: string; username: string; isAdmin?: boolean; is_admin?: boolean }>,
  register: (_username: string, _password: string) =>
    Promise.reject(new Error("Desktop mode does not use web register")) as Promise<{ token: string; user_id: string; username: string; isAdmin?: boolean; is_admin?: boolean }>,
  bootstrap: () => invoke<{ groups: GroupState["group"][] }>("bootstrap"),
  getRuntimeMetrics: () => invoke<RuntimeMetrics>("runtime_metrics"),
  getMonitorAlerts: () => invoke<AlertReport>("monitor_alerts"),
  saveMonitorLimits: (edit: LimitEdit) => invoke<Limits>("save_monitor_limits", { edit }),
  exportLogs: (query: LogSearch) => invoke<number | null>("export_logs", { query }),
  searchLogs: (query: LogSearch) => invoke<LogPage>("search_logs", { query }),
  monitorTrace: (runId: string) => invoke<Trace>("monitor_trace", { runId }),
  notificationTarget: (id: string) => invoke<NoticeTarget>("notification_target", { id }),
  listNotifications: () => invoke<InboxItem[]>("list_notifications"),
  readNotifications: (ids: string[]) => invoke<InboxItem[]>("read_notifications", { mark: { ids } }),
  getHostMetrics: () => invoke<HostMetrics>("host_metrics"),
  platformReport: (window: WindowQuery) =>
    invoke<Report>("platform_report", { window }),
  sceneHistory: (groupId: string, memberId: string, beforeRunId?: string) =>
    invoke<SceneHistory>("scene_history_cmd", { groupId, page: { memberId, beforeRunId } }),
  updateGroupScene: (groupId: string, input: SceneRoom) =>
    invoke<SceneRoom>("update_group_scene_cmd", { groupId, input }),
  getGroupState: (groupId: string) => invoke<GroupState>("get_group_state", { groupId }),
  markGroupRead: (_groupId: string) => Promise.resolve({ ok: true as const }),
  listPresence: () => Promise.resolve({ onlineUserIds: [] as string[] }),
  listMessagesBefore: (groupId: string, beforeCreatedAt: number, beforeId: string, limit?: number) =>
    invoke<MessagePage>("list_messages_before", { groupId, beforeCreatedAt, beforeId, limit }),
  getMessageChannelPart: (groupId: string, messageId: string, channel: "thinking" | "artifact") =>
    invoke<MessageChannelPart>("get_message_channel_part", { groupId, messageId, channel }),
  createGroup: (input: {
    name: string; workspacePath: string; ownerName: string; presetRoles?: string[];
    groupKind?: "project" | "chat";
  }) =>
    invoke<GroupState>("create_group", { input }),
  addMember: async (input: AddMemberInput) =>
    invoke<AddMemberResult>("add_member", { input: memberInput(input) }),
  listJoinableUsers: (groupId: string) =>
    invoke<{ id: string; username: string }[]>("list_joinable_users", { groupId }),
  revokeInvite: (_groupId: string, _memberId: string) =>
    Promise.reject(new Error("Invitations are web-only")) as Promise<{ revoked: boolean }>,
  getInvitePreview: (_token: string) =>
    Promise.reject(new Error("Invite links are web-only")) as Promise<InvitePreview>,
  acceptInvite: (_token: string) =>
    Promise.reject(new Error("Invite links are web-only")) as Promise<Member>,
  verify: async () => ({ sub: "desktop", username: "desktop", isAdmin: true }),
  previewGroupDeletion: (groupId: string) =>
    invoke<DeletionPreview>("preview_group_deletion_cmd", { groupId }),
  deleteProjectGroup: (groupId: string, name: string, confirmation: string) =>
    invoke<{ groupId: string }>("delete_project_group_cmd", { groupId, name, confirmation }),
  previewGroupArchive: (groupId: string, archived: boolean) =>
    invoke<ArchivePreview>("preview_group_archive_cmd", { groupId, archived }),
  applyGroupArchive: (groupId: string, archived: boolean, confirmation: string | null) =>
    invoke<Group>("apply_group_archive_cmd", { groupId, archived, confirmation }),
  setGroupArchived: (groupId: string, archived: boolean) =>
    invoke<Group>("set_group_archived_cmd", { groupId, archived }),
  updateMemberModel: (memberId: string, model: string | null) =>
    invoke<Member>("update_member_model_cmd", { memberId, model }),
  setMemberApiKey: (memberId: string, apiKey: string | null) =>
    invoke<Member>("set_member_api_key", { memberId, apiKey }),
  setMemberApiUrl: (memberId: string, apiUrl: string | null) =>
    invoke<Member>("set_member_api_url", { memberId, apiUrl }),
  checkForUpdate: (manifestUrl?: string) =>
    invoke<import("./types").UpdateCheckResult>("check_for_update", { manifestUrl }),
  downloadUpdate: (url: string, expectedSha256?: string | null) =>
    invoke<string>("download_update", { url, expectedSha256 }),
  exitAndInstall: (installerPath: string) =>
    invoke<void>("exit_and_install", { installerPath }),
  removeMember: (groupId: string, memberId: string) => invoke<void>("remove_member", { groupId, memberId }),
  purgeMember: (groupId: string, memberId: string) => invoke<void>("purge_member", { groupId, memberId }),
  setAdmin: (groupId: string, memberId: string | null) => invoke<GroupState>("set_admin", { groupId, memberId }),
  listWaitingRequests: (groupId: string) => invoke<Waiting[]>("list_waiting_requests", { groupId }),
  saveWaitingRequest: (groupId: string, input: WaitingInput) => invoke<Waiting>("save_waiting_request", { groupId, input }),
  removeWaitingRequest: (groupId: string, id: string) => invoke<null>("remove_waiting_request", { groupId, id }),
  sendWaitingRequest: (groupId: string, id: string, versionId: string) =>
    invoke<SendResult>("send_waiting_request", { groupId, id, versionId }),
  sendMessage: (groupId: string, senderMemberId: string, content: string, mentionMemberIds: string[]) =>
    isRetiredCommand(content) ? rejectRetiredCommand() :
    invoke("send_message", { groupId, senderMemberId, content, mentionMemberIds }),
  ...disabledCampaigns,
  getRunDelivery: (runId: string) => invoke<import("./types").RunDelivery>("get_run_delivery", { runId }),
  listAgentGitActions: (groupId: string) =>
    invoke<AgentGitView>("list_agent_git_actions", { groupId }),
  decideAgentGitAction: (groupId: string, id: string, decision: AgentGitDecision) =>
    invoke<AgentGitView>("decide_agent_git_action", { groupId, id, decision }),
  queueAction: (input: QueueAction) => invoke<string | null>("queue_action", { input }),
  cancelRun: (runId: string) => invoke<void>("cancel_run", { runId }),
  retryRun: (runId: string) => invoke<string>("retry_run", { runId }),
  setRunReview: (runId: string, decision: "approved" | "rejected") => invoke<void>("set_run_review", { runId, decision }),
  voteMessage: (messageId: string, memberId: string, vote: "up" | "down" | null) =>
    invoke<import("./types").MessageFeedback>("vote_message", { messageId, memberId, vote }),
  getMessageFeedback: (messageId: string, memberId: string) =>
    invoke<import("./types").MessageFeedback>("get_message_feedback", { messageId, memberId }),
  getRunPhases: (runId: string) => invoke<import("./types").RunPhaseEntry[]>("get_run_phases", { runId }),
  detectAgent: (memberId: string) => invoke<string>("detect_agent", { memberId }),
  getSettings: () => invoke<RuntimeSettings>("get_runtime_settings"),
  getAgentModels: async () => ({
    adapters: {} as Record<string, string[]>,
    cursorSource: "fallback" as const,
    cursorSyncedAt: null as number | null,
    todos: ["Desktop: live Cursor model sync is Web-server only"] as string[],
  }),
  listCliAdapters: async () => [] as { id: string; displayName: string }[],
  refreshAgentModels: async () => {
    throw new Error("Desktop mode: agent-models refresh 仅 Web 服务可用");
  },
  getMetricsLatest: () => Promise.reject(new Error("metrics API is web-only")) as Promise<import("./types").MetricsSample>,
  listActiveRuns: (_groupId: string) => Promise.resolve([] as import("./types").TaskRun[]),
   updateSettings: (settings: RuntimeSettings) => invoke<RuntimeSettings>("update_runtime_settings", { settings }),
   ocrImage: (imagePath: string) => invoke<string>("ocr_image", { imagePath }),
   getPresetRoles: () => invoke<PresetRole[]>("get_preset_roles_command"),
  ocrImageBase64: (base64Data: string) => invoke<string>("ocr_image_base64", { base64Data }),

  // PM: Roadmap Items
  listRoadmapItems: (groupId: string) => invoke<RoadmapItem[]>("list_roadmap_items", { groupId }),
  createRoadmapItem: (input: CreateRoadmapItemInput) => invoke<RoadmapItem>("create_roadmap_item", { input }),
  updateRoadmapItem: (id: string, input: UpdateRoadmapItemInput) => invoke<RoadmapItem>("update_roadmap_item", { id, input }),
  deleteRoadmapItem: (id: string) => invoke<void>("delete_roadmap_item", { id }),

  // PM: Features
  listFeatures: (groupId: string) => invoke<Feature[]>("list_features", { groupId }),
  createFeature: (input: CreateFeatureInput) => invoke<Feature>("create_feature", { input }),
  updateFeature: (id: string, input: UpdateFeatureInput) => invoke<Feature>("update_feature", { id, input }),
  deleteFeature: (id: string) => invoke<void>("delete_feature", { id }),

  // PM: Feature Tasks
  listFeatureTasks: (featureId: string) => invoke<FeatureTask[]>("list_feature_tasks", { featureId }),
  createFeatureTask: (input: CreateFeatureTaskInput) => invoke<FeatureTask>("create_feature_task", { input }),
  updateFeatureTask: (id: string, input: UpdateFeatureTaskInput) => invoke<FeatureTask>("update_feature_task", { id, input }),
  deleteFeatureTask: (id: string) => invoke<void>("delete_feature_task", { id }),

  // PM: Aggregated State
  getRoadmapState: (groupId: string) => invoke<RoadmapState>("get_roadmap_state", { groupId }),

  listRoadmapOrchestrations: async (_groupId: string) => [] as import("./types").RoadmapOrchestration[],
  startRoadmapItem: async (_id: string) => { throw new Error("路线图编排请在 Web 灰度环境使用"); },
  pauseRoadmapOrchestration: async (_id: string) => { throw new Error("路线图编排请在 Web 灰度环境使用"); },
  resumeRoadmapOrchestration: async (_id: string) => { throw new Error("路线图编排请在 Web 灰度环境使用"); },
  cancelRoadmapOrchestration: async (_id: string) => { throw new Error("路线图编排请在 Web 灰度环境使用"); },

  ...disabledExperienceWrites,
  queryExperiences: (groupId: string, query?: string, limit?: number) =>
    invoke<Experience[]>("query_experiences", { groupId, query: query ?? null, limit: limit ?? null }),

  // Logs
  listLogs: (filter: LogQueryFilter = {}) =>
    invoke<LogEntry[]>("list_logs", {
      limit: filter.limit ?? null, offset: filter.offset ?? null,
      level: filter.level ?? null, source: filter.source ?? null, since: filter.since ?? null,
    }),
  countLogs: (level?: LogLevel, source?: string) =>
    invoke<number>("count_logs", { level: level ?? null, source: source ?? null }).then((count) => ({ count })),
  clearLogs: () => invoke<void>("clear_logs"),

  listServerDir: (path: string) => invoke<DirListing>("list_server_dir", { path }),
  createServerDir: (parent: string, name: string) =>
    invoke<string>("create_server_dir", { parent, name }).then((path) => ({ path })),
  listGroupExtensions: async (_groupId: string) => [] as import("./types").ExtensionStatus[],
  setExtensionEnabled: async (_groupId: string, _extId: string, _enabled: boolean): Promise<import("./types").ExtensionStatus> => {
    throw new Error("Desktop mode: Extension Host 仅 Web 服务可用");
  },
  setPanelliveEnabled: async (_groupId: string, _enabled: boolean) => {
    throw new Error("Desktop mode: PanelLive Extension Host 仅 Web 服务可用");
  },
  dispatchA2a: async () => {
    throw new Error("Desktop mode: A2A dispatch 仅 Web 服务可用");
  },
  acceptVersionSuggestion: (groupId: string, runId: string) =>
    invoke<ProjectVersion>("accept_version_suggestion", { groupId, runId }),
  previewVersionGit: (versionId: string, kind: VersionGitBinding["kind"], value: string) =>
    invoke<VersionGitPreview>("preview_version_git", { versionId, kind, value }),
  setVersionGit: (versionId: string, binding: VersionGitPreview | null) =>
    invoke<ProjectVersion>("set_version_git", { versionId, binding }),
  previewGitRelease: (versionId: string, mode: GitReleaseMode) =>
    invoke<GitReleasePreview>("preview_git_release", { versionId, mode }),
  confirmGitRelease: (versionId: string, previewId: string) =>
    invoke<ProjectVersion>("confirm_git_release", { versionId, previewId }),
  recoverGitRelease: (versionId: string) =>
    invoke<ProjectVersion>("recover_git_release", { versionId }),
  decideVersionAcceptance: (versionId: string, input: VersionAcceptanceInput) =>
    invoke<Acceptance>("decide_version_acceptance", { versionId, input }),
  selectCurrentVersion: (groupId: string, versionId: string) =>
    invoke<import("./types").ProjectVersion>("select_current_version", { groupId, versionId }),
  getVersionBoard: (groupId: string) => invoke<import("./types").VersionBoard>("get_version_board", { groupId }),
  createProjectVersion: (input: { groupId: string; name?: string; mode?: string; what?: string; who?: string; how?: string; oneLiner?: string; requesterMemberId?: string }): Promise<import("./types").ProjectVersion> =>
    invoke<import("./types").ProjectVersion>("create_project_version", { input }),
  updateVersionRoadmap: (versionId: string, input: UpdateRoadmapInput): Promise<import("./types").ProjectVersion> =>
    invoke<import("./types").ProjectVersion>("update_version_roadmap", { versionId, input }),
  startVersionAsk: (versionId: string, senderMemberId: string): Promise<{ version: import("./types").ProjectVersion; runId: string }> =>
    invoke<{ version: import("./types").ProjectVersion; runId: string }>("start_version_ask", { versionId, senderMemberId }),
  cancelVersionAsk: (versionId: string): Promise<import("./types").ProjectVersion> =>
    invoke<import("./types").ProjectVersion>("cancel_version_ask", { versionId }),
  approveVersionWaves: (versionId: string, waves?: { title: string }[]): Promise<{ version: import("./types").ProjectVersion; waves: import("./types").Wave[] }> =>
    invoke<{ version: import("./types").ProjectVersion; waves: import("./types").Wave[] }>("approve_version_waves", { versionId, waves }),
  playWave: (waveId: string, senderMemberId: string): Promise<{ wave: import("./types").Wave; runId: string }> =>
    invoke<{ wave: import("./types").Wave; runId: string }>("play_wave", { waveId, senderMemberId }),
  pauseWave: (waveId: string): Promise<import("./types").Wave> =>
    invoke<import("./types").Wave>("pause_wave", { waveId }),
  advanceWave: (waveId: string): Promise<import("./types").Wave> =>
    invoke<import("./types").Wave>("advance_wave", { waveId }),
  playVersion: (versionId: string, senderMemberId: string): Promise<{ wave: import("./types").Wave | null; runId?: string; status?: string }> =>
    invoke<{ wave: import("./types").Wave | null; runId?: string; status?: string }>("play_version", { versionId, senderMemberId }),
  pauseVersion: (versionId: string): Promise<{ ok: boolean }> =>
    invoke<{ ok: boolean }>("pause_version", { versionId }),
  releaseVersion: (versionId: string, gitTag?: string): Promise<import("./types").ProjectVersion> =>
    invoke<import("./types").ProjectVersion>("release_version", { versionId, gitTag }),
  updateGroupWorkspace: (groupId: string, workspacePath: string) =>
    invoke<Group>("update_group_workspace_cmd", { groupId, workspacePath }),
  updateMemberWorkspace: (memberId: string, workspacePath: string) =>
    invoke<Member>("update_member_workspace_cmd", { memberId, workspacePath }),
  getGroupRules: (groupId: string) => invoke<GroupRules>("get_group_rules", { groupId }),
  setGroupRules: (input: GroupRulesInput) => invoke<GroupRules>("set_group_rules", { input }),
  getGroupAnnouncement: (groupId: string) =>
    invoke<Group>("get_group_announcement", { groupId }),
  setGroupAnnouncement: (groupId: string, announcement: string) =>
    invoke<Group>("set_group_announcement_cmd", { groupId, announcement }),
  opsReleaseStatus: () => invoke<ReleaseStatus>("ops_release_status"),
  opsJob: () => invoke<OpsJobState>("ops_job_status"),
  opsRunTestGate: () => invoke<void>("ops_run_test_gate"),
  opsDeployCanary: () => invoke<void>("ops_deploy_canary"),

  // Agent 配置：一键导入（仅 Web 服务；桌面态抛提示但保持类型与 Web 一致）
  agentConfigStatus: async (): Promise<import("./api-web").AgentEnvStatus> => {
    throw new Error("Agent 配置（一键导入/导出）仅 Web 服务可用");
  },
  agentConfigExport: async (includeSecrets: boolean): Promise<import("./api-web").AgentConfigBundle> => {
    void includeSecrets;
    throw new Error("Agent 配置（一键导入/导出）仅 Web 服务可用");
  },
  agentConfigImport: async (
    bundle: Partial<import("./api-web").AgentConfigBundle>,
    autoInstall: boolean,
    overwrite = true,
  ): Promise<import("./api-web").ImportReport> => {
    void bundle; void autoInstall; void overwrite;
    throw new Error("Agent 配置（一键导入/导出）仅 Web 服务可用");
  },
  agentConfigInstall: async (cli: string): Promise<{ cli: string; ok: boolean; detail: string }> => {
    void cli;
    throw new Error("Agent 配置（一键导入/导出）仅 Web 服务可用");
  },
  // === 群组级 Goal（P3 自治循环） ===
  listGoals: (groupId: string) => invoke<Goal[]>("list_goals", { groupId }),
  getGoal: (goalId: string) => invoke<Goal | null>("get_goal", { goalId }),
  createGoal: (input: CreateGoalInput) => invoke<Goal>("create_goal", { input }),
  startGoal: (goalId: string) => invoke<Goal>("start_goal", { goalId }),
  pauseGoal: (goalId: string) => invoke<Goal>("pause_goal", { goalId }),
  approveGoal: (goalId: string) => invoke<Goal>("approve_goal", { goalId }),
  decideGoalChange: (input: GoalChangeInput) => invoke<Goal>("decide_goal_change", { input }),
  decideGoalAcceptance: (input: GoalAcceptanceInput) => invoke<Goal>("decide_goal_acceptance", { input }),
  abortGoal: (goalId: string) => invoke<Goal>("abort_goal", { goalId }),
  advanceGoal: (goalId: string) => invoke<Goal>("advance_goal", { goalId }),
  setGoalAutoAdvance: (goalId: string, enabled: boolean) =>
    invoke<Goal>("set_goal_auto_advance", { goalId, enabled }),
};
