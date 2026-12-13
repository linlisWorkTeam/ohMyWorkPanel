import type { NoticeTarget } from "./notifications/NoticeDetail";
import type { InboxItem } from "./notifications/inbox";
import type { Trace } from "./observability/trace";
import type { LogPage, LogSearch } from "./observability/logSearch";
import type { AlertReport, Limits, LimitEdit } from "./observability/alerts";
import type { HostMetrics, Report, RuntimeMetrics, WindowQuery } from "./observability/report";
import type { SceneHistory } from "./scene/history";
import type { SceneRoom } from "./scene/room";
import { memberInput, type AddMemberInput } from "./members/addMember";
import { disabledExperienceWrites } from "./observability/experienceAccess";
import { invoke } from "@tauri-apps/api/core";
import { desktopModelCatalog } from "./members/modelCatalog";
import { desktopModelChoice } from "./members/modelChoice";
import { desktopCliLimits } from "./members/cliLimits";
import { desktopPanelTools } from "./members/panelTools";
import { desktopEffort } from "./members/effort";
import { desktopMemberCli } from "./members/memberCli";
import { desktopWorkerProfiles } from "./members/workerProfile";
import type { Waiting, WaitingInput, SendResult, Acceptance, ProjectVersion, VersionAcceptanceInput, VersionGitBinding, VersionGitPreview, GitReleaseMode, GitReleasePreview } from "./types";
import type {
  AgentGitDecision, AgentGitView, GroupRules, GroupRulesInput, GroupState, Member, MessageChannelPart, MessagePage, QueueAction, PresetRole, RuntimeSettings,
  RoadmapItem, Feature, FeatureTask, RoadmapState,
  CreateRoadmapItemInput, UpdateRoadmapItemInput,
  CreateFeatureInput, UpdateFeatureInput,
  CreateFeatureTaskInput, UpdateFeatureTaskInput,
  Experience, LogEntry, LogLevel, LogQueryFilter,
  DirListing, Group, ReleaseStatus, OpsJobState,
} from "./types";
import { disabledCampaigns, isRetiredCommand, rejectRetiredCommand } from "./marketing/retired";

export const api = {
  ...desktopWorkerProfiles(invoke),
  ...desktopMemberCli(invoke),
  ...desktopEffort(invoke),
  ...desktopModelCatalog(invoke),
  ...desktopModelChoice(invoke),
  ...desktopCliLimits(invoke),
  ...desktopPanelTools(invoke),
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
    invoke<Member>("add_member", { input: memberInput(input) }),
  listJoinableUsers: (groupId: string) =>
    invoke<{ id: string; username: string }[]>("list_joinable_users", { groupId }),
  getInvitePreview: (_token: string) =>
    Promise.reject(new Error("Invite links are web-only")) as Promise<import("./types").InvitePreview>,
  acceptInvite: (_token: string) =>
    Promise.reject(new Error("Invite links are web-only")) as Promise<Member>,
  verify: async () => ({ sub: "desktop", username: "desktop", isAdmin: true }),
  markGroupRead: (_groupId: string) => Promise.resolve({ ok: true as const }),
  listPresence: () => Promise.resolve({ onlineUserIds: [] as string[] }),
  setGroupArchived: (groupId: string, archived: boolean) =>
    invoke<Group>("set_group_archived_cmd", { groupId, archived }),
  updateMemberModel: (memberId: string, model: string | null) =>
    invoke<Member>("update_member_model_cmd", { memberId, model }),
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
  detectAgent: (memberId: string) => invoke<string>("detect_agent", { memberId }),
  getSettings: () => invoke<RuntimeSettings>("get_runtime_settings"),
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
  countLogs: (level?: LogLevel) =>
    invoke<number>("count_logs", { level: level ?? null }).then((count) => ({ count })),
  clearLogs: () => invoke<void>("clear_logs"),

  listServerDir: (path: string) => invoke<DirListing>("list_server_dir", { path }),
  createServerDir: (parent: string, name: string) =>
    invoke<string>("create_server_dir", { parent, name }).then((path) => ({ path })),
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
  getVersionBoard: async (): Promise<import("./types").VersionBoard> => {
    throw new Error("Desktop mode: 版本页仅 Web 服务可用");
  },
  createProjectVersion: async (): Promise<import("./types").ProjectVersion> => {
    throw new Error("Desktop mode: 版本页仅 Web 服务可用");
  },
  updateVersionRoadmap: async (): Promise<import("./types").ProjectVersion> => {
    throw new Error("Desktop mode: 版本页仅 Web 服务可用");
  },
  startVersionAsk: async (): Promise<{ version: import("./types").ProjectVersion; runId: string }> => {
    throw new Error("Desktop mode: 版本页仅 Web 服务可用");
  },
  cancelVersionAsk: async (): Promise<import("./types").ProjectVersion> => {
    throw new Error("Desktop mode: 版本页仅 Web 服务可用");
  },
  approveVersionWaves: async (): Promise<{ version: import("./types").ProjectVersion; waves: import("./types").Wave[] }> => {
    throw new Error("Desktop mode: 版本页仅 Web 服务可用");
  },
  playWave: async (): Promise<{ wave: import("./types").Wave; runId: string }> => {
    throw new Error("Desktop mode: 版本页仅 Web 服务可用");
  },
  pauseWave: async (): Promise<import("./types").Wave> => {
    throw new Error("Desktop mode: 版本页仅 Web 服务可用");
  },
  advanceWave: async (): Promise<import("./types").Wave> => {
    throw new Error("Desktop mode: 版本页仅 Web 服务可用");
  },
  playVersion: async (): Promise<{ wave: import("./types").Wave | null; runId?: string; status?: string }> => {
    throw new Error("Desktop mode: 版本页仅 Web 服务可用");
  },
  pauseVersion: async (): Promise<{ ok: boolean }> => {
    throw new Error("Desktop mode: 版本页仅 Web 服务可用");
  },
  releaseVersion: async (): Promise<import("./types").ProjectVersion> => {
    throw new Error("Desktop mode: 版本页仅 Web 服务可用");
  },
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
};
