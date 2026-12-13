export type MemberKind = "user" | "agent" | "chatbot";
export type RunStatus = "queued" | "running" | "awaiting_review" | "changes_requested" | "completed" | "failed" | "cancelled" | "interrupted";
export type RunPhase =
  | "queued"
  | "starting"
  | "preparing"
  | "cli_spawn"
  | "awaiting_first_token"
  | "streaming"
  | "finalizing"
  | "completed"
  | "failed"
  | string;

export interface Group {
  id: string;
  name: string;
  workspacePath: string;
  ownerMemberId: string;
  adminMemberId: string | null;
  createdAt: number;
  announcement?: string;
  announcementUpdatedAt?: number | null;
  /** project (default) | chat */
  groupKind?: "project" | "chat" | string;
  archived?: boolean;
  /** Built-in seed group — not deletable; may allow absolute agent workspace. */
  isSystem?: boolean;
  /** Unread messages for current viewer (sidebar badge). */
  unreadCount?: number;
}

export interface DirEntryInfo {
  name: string;
  path: string;
  isDir: boolean;
}

export interface DirListing {
  path: string;
  parent: string | null;
  entries: DirEntryInfo[];
}

export interface ReleaseSlotStatus {
  slot: string;
  port: number;
  httpStatus: number | null;
  release: Record<string, unknown> | null;
  dataDir: string;
}

export interface ReleaseStatus {
  prod: ReleaseSlotStatus;
  canary: ReleaseSlotStatus;
  note: string;
}

export interface OpsJobState {
  running: boolean;
  kind: string;
  exitCode: number | null;
  log: string;
  startedAt: number | null;
  finishedAt: number | null;
}

export interface Member {
  id: string;
  groupId: string;
  kind: MemberKind;
  displayName: string;
  avatarColor: string;
  roleDescription: string;
  isActive: boolean;
  adapter: "mock" | "codex" | "claude-code" | "opencode" | "openclaw" | "cursor" | "dsh" | "chatbot-opencode-go" | "chatbot-deepseek" | "chatbot-custom" | "custom" | string | null;
  executablePath: string | null;
  runtimeStatus: "unknown" | "ready" | "unavailable" | "missing" | "disabled" | "retiring" | null;
  tags: string;
  createdAt: number;
  workspacePath?: string | null;
  apiKeySet?: boolean;
  keepAlive?: boolean;
  warmStatus?: string | null;
  /** Preferred model; empty/null = provider default */
  model?: string | null;
  /** Custom OpenAI-compatible base URL (chatbot provider "custom") */
  apiUrl?: string | null;
  /** Linked login users.id for kind=user */
  authUserId?: string | null;
  /** Pending invite (user with no authUserId yet) */
  invitePending?: boolean;
  /** Platform-locked bootstrap agent (bootstrap-dsh / linlis-super-harness): read-only, cannot be edited/removed/reassigned. */
  systemLocked?: boolean;
}

/** addMember response may include invite link fields (web). */
export type AddMemberResult = Member & {
  inviteToken?: string | null;
  inviteUrl?: string | null;
  inviteExpiresAt?: number | null;
};

export interface InvitePreview {
  groupName: string;
  displayName: string;
  expiresAt: number;
  valid: boolean;
  reason?: string | null;
}

export interface Message {
  id: string;
  groupId: string;
  senderMemberId: string;
  parentRunId: string | null;
  content: string;
  status: string;
  createdAt: number;
  /** Full thinking text is lazy-loaded on expand */
  hasThinking?: boolean;
  /** Full artifact text is lazy-loaded on expand */
  hasArtifact?: boolean;
}

export interface MessageChannelPart {
  messageId: string;
  channel: string;
  text: string;
}

export interface RunEvidence {
  files: string[];
  diff: string | null;
  tokens: number | null;
  tests: string[];
  artifacts: string[];
}

export interface RunDelivery {
  runId: string;
  elapsedMs: number | null;
  adapter: RunEvidence;
  reported: RunEvidence;
}

export interface TaskRun {
  contextReads?: Array<{ kind: "knowledge" | "history"; count: number }>;
  cliSession?: "new" | "resumed" | "rebuilt" | "unavailable" | "isolated" | null;
  id: string;
  groupId: string;
  rootMessageId: string;
  agentMemberId: string;
  parentRunId: string | null;
  depth: number;
  status: RunStatus;
  outputMessageId: string | null;
  errorMessage: string | null;
  reviewStatus: "pending" | "approved" | "rejected" | null;
  reviewerMemberId: string | null;
  createdAt: number;
  startedAt: number | null;
  completedAt: number | null;
  phase?: RunPhase | null;
  phaseUpdatedAt?: number | null;
}

export interface MessageFeedback {
  up: number;
  down: number;
  myVote?: "up" | "down" | null;
}

export interface RunPhaseEntry {
  phase: string;
  note: string;
  createdAt: number;
}

export interface CollaborationCard {
  id: string;
  messageId: string;
  direction: "incoming" | "outgoing";
  peerName: string;
  scope: "conversation" | "experience" | "memory" | "roadmap" | "version" | "tasks";
  question: string;
  status: "pending" | "accepted" | "rejected" | "unavailable" | "retrying" | "manual" | "ended" | "forwarded";
  depth?: number;
  summary?: string | null;
  waitMode?: "hold" | "yield";
  holding?: boolean;
  priority?: "high" | "normal" | "low";
  attempt?: number;
  nextRetryAt?: number | null;
  runId?: string;
  requesterMemberId?: string;
  decisionId?: string;
}

export interface HandoffCard {
  sourceMessageId: string;
  sourceMemberId: string;
  targetMemberId: string;
  status: "delivered" | "declined" | "invalid" | "missing";
  fields?: {
    objective: string;
    completed: string;
    paths: string;
    decisions: string;
    verification: string;
    openIssues: string;
    nextSteps: string;
  } | null;
}

export interface ReviewRule {
  mode: "all" | "agent" | "keyword";
  agentMemberId?: string | null;
  keyword?: string | null;
  reviewerMemberId: string;
}

export interface GroupRulesInput {
  groupId: string;
  announcement: string;
  reviewRules: ReviewRule[];
  conflictKeywords: string[];
}

export interface GroupRules extends GroupRulesInput {
  canEdit: boolean;
  notice?: string | null;
}

export interface QueueItem {
  runId: string;
  agentMemberId: string;
  requesterMemberId: string;
  instruction: string;
  error: string | null;
  priority: boolean;
  collaborationPriority?: CollaborationCard["priority"] | "resume";
  goalPriority?: GoalPriority;
  resumable?: boolean;
  conflictKeywords?: string[];
  reviewDecision?: boolean;
  waveStage?: "plan" | "work" | "check" | "precheck";
  reviewRework?: boolean;
  appended?: string[];
}

export interface RunningTask {
  runId: string;
  agentMemberId: string;
  requesterMemberId: string;
  appended: string[];
  warningId: string | null;
}

export interface QueueAction {
  groupId: string;
  action: "retry" | "skip" | "terminate" | "jump" | "edit" | "cancel" | "reorder" | "clear"
    | "allow_conflict" | "cancel_conflict" | "revise_conflict"
    | "collab_retry" | "collab_end"
    | "pause" | "resume" | "append" | "continue_waiting";
  decisionId?: string;
  warningId?: string;
  runId?: string;
  instruction?: string;
  agentMemberId?: string;
  order?: string[];
}

export interface AgentGitApproval {
  workspacePath: string;
  sourceBranch: string;
  sourceSha: string;
  targetBranch: string;
  targetSha: string | null;
  destination: string | null;
}

export interface AgentGitItem {
  id: string;
  runId: string;
  agentMemberId: string;
  action: "status" | "diff" | "log" | "branch" | "commit" | "push" | "merge";
  status: "queued" | "running" | "completed" | "failed" | "skipped" | "awaitingApproval" | "rejected";
  approval?: AgentGitApproval | null;
  reason: string;
  canRetry: boolean;
  createdAt: number;
}

export interface AgentGitView {
  canManage: boolean;
  items: AgentGitItem[];
}

export type AgentGitDecision = "retry" | "skip" | "approve" | "reject";

export interface QueueState {
  goalRunIds?: string[];
  gitActivity?: string | null;
  pending: QueueItem[];
  waiting: QueueItem[];
  running?: RunningTask | null;
  appendHistory?: Record<string, string[]>;
}

export interface ReworkInfo {
  originalRunId: string;
  round: number;
  feedback: string;
  requesterMemberId: string;
  decision?: boolean;
}

export interface GroupState {
  scene?: import("./scene/room").SceneRoom;
  delegations?: Array<{ runId: string; fromMemberId: string; kind: "task" | "goal" }>;
  versionBindings?: Record<string, string>;
  reworks?: Record<string, ReworkInfo>;
  queue?: QueueState;
  group: Group;
  members: Member[];
  messages: Message[];
  runs: TaskRun[];
  handoffs?: HandoffCard[];
  collaborations?: CollaborationCard[];
  isolatedCollaborationRunIds?: string[];
  /** Older than hot window (default 100) still in DB */
  messagesHasMore?: boolean;
  messagesTotal?: number;
}

export interface MessagePage {
  messages: Message[];
  hasMore: boolean;
}

export interface ChatEvent {
  kind: "message_created" | "message_delta" | "run_status" | "member_removed" | "scheduler_error" | "run_heartbeat" | "ws_reconnected" | "presence" | "presence_snapshot" | string;
  groupId: string;
  runId: string | null;
  messageId: string | null;
  delta: string | null;
  status: RunStatus | string | null;
  error: string | null;
  userId?: string | null;
  online?: boolean | null;
  onlineUserIds?: string[] | null;
  /** thinking | artifact | final */
  channel?: string | null;
  /** When true, delta replaces channel text instead of appending */
  replace?: boolean | null;
  phase?: RunPhase | null;
  elapsedMs?: number | null;
  totalMs?: number | null;
  seq?: number | null;
  deltaCount?: number | null;
  rssMib?: number | null;
}

export interface PresetRole {
  name: string;
  adapter: string;
  roleDescription: string;
  avatarColor: string;
}

export interface RuntimeSettings {
  maxConcurrentRuns: number;
  runTimeoutSeconds: number;
  contextMessageLimit: number;
  /** Chat group / chatbot native window (default 12). */
  chatContextMessageLimit?: number;
  maxDelegationDepth: number;
  heartbeatAuto?: boolean;
  heartbeatFocusSeconds?: number;
  heartbeatBackgroundSeconds?: number;
}

export interface MetricsSample {
  rssMib: number;
  cpuPct: number;
  ts: number;
}

export interface ExtensionTab {
  id: string;
  title: string;
  route: string;
  entry: string;
  peerOf?: string[];
  disabledWhenUnloaded?: boolean;
}

export interface ExtensionStatus {
  id: string;
  name: string;
  version: string;
  kind: string;
  enabled: boolean;
  healthy: boolean;
  healthDetail: string;
  baseUrl: string;
  tabs: ExtensionTab[];
  a2aSkills: string[];
  mediaPlane: string;
}

export interface A2aDispatchResult {
  accepted: boolean;
  skill: string;
  sessionId?: string | null;
  message: string;
}

/** V1.3.0 Version / Wave board */
export interface GitTagInfo {
  name: string;
  sha: string;
  date?: string | null;
  subject?: string | null;
  isVirtual: boolean;
}

export interface GitSnapshot {
  isGitRepo: boolean;
  headSha?: string | null;
  headMatchesLatestTag: boolean;
  finishLastRound: boolean;
  tags: GitTagInfo[];
  recentCommits: { sha: string; subject: string }[];
  error?: string | null;
}

export interface ProjectVersion {
  id: string;
  groupId: string;
  name: string;
  gitTag?: string | null;
  gitSha?: string | null;
  kind: string;
  status: string;
  what: string;
  who: string;
  how: string;
  oneLiner: string;
  requesterMemberId?: string | null;
  createdAt: number;
  updatedAt: number;
  releasedAt?: number | null;
}

export interface Wave {
  id: string;
  versionId: string;
  groupId: string;
  idx: number;
  title: string;
  status: string;
  phase: string;
  phaseCursor: string;
  playState: string;
  summary: string;
  createdAt: number;
  updatedAt: number;
}

export interface VersionGitBinding {
  kind: "tag" | "branch" | "commit";
  value: string;
  sha: string;
}

export interface VersionGitPreview extends VersionGitBinding {
  previewId: string;
}

export type GitReleaseMode = "commit" | "workspace" | "panel";

export interface GitReleasePreview {
  previewId: string;
  versionId: string;
  mode: GitReleaseMode;
  snapshotRef?: string | null;
  workspacePath: string;
  branch: string | null;
  head: string | null;
  files: string[];
  message: string;
}

export interface GitReleaseReceipt {
  versionId: string;
  mode: GitReleaseMode;
  snapshotRef?: string | null;
  status: "pending" | "failed" | "released";
  branch: string | null;
  commit: string | null;
  reason: string;
}

export type RoadmapText = Pick<ProjectVersion, "oneLiner" | "what" | "who" | "how">;

export interface UpdateRoadmapInput extends Partial<RoadmapText> {
  name?: string;
  requesterMemberId?: string;
  reviewedDraftRunId?: string;
}

export interface Clarification {
  versionId: string;
  requesterMemberId: string;
  adminMemberId: string;
  turns: { runId: string; question: string }[];
  draft?: (RoadmapText & { runId: string }) | null;
}

export interface WaveProgress {
  waveId: string;
  stage: "plan" | "work" | "check" | "done";
  reason: string;
  runId?: string | null;
  tasks: { memberId: string; instruction: string; runId?: string | null; status: string }[];
}

export interface VersionEvidence {
  files: string[];
  tests: string[];
  artifacts: string[];
  diffs: number;
}

export interface VersionReport {
  fingerprint: string;
  roadmap: Pick<ProjectVersion, "name"> & RoadmapText;
  waves: Pick<Wave, "idx" | "title" | "status" | "summary">[];
  requirements: number;
  completed: number;
  runs: number;
  elapsedMs: number | null;
  missingElapsed: number;
  tokens: number | null;
  missingTokens: number;
  adapter: VersionEvidence;
  reported: VersionEvidence;
  problems: string[];
  truncated: boolean;
}

export interface Acceptance {
  versionId: string;
  reportId: string;
  status: "checking" | "blocked" | "pending" | "approved" | "rejected" | "stale";
  adminMemberId: string;
  runId?: string | null;
  reason: string;
  issues: string[];
  risks: string[];
  decidedBy?: string | null;
  report: VersionReport;
}

export interface VersionAcceptanceInput {
  action: "recheck" | "approve" | "reject";
  senderMemberId: string;
  reportId?: string;
  reason?: string;
}

export interface WaitingInput {
  senderMemberId: string;
  content: string;
  mentionMemberIds: string[];
}

export interface Waiting extends WaitingInput {
  id: string;
  groupId: string;
  targetMemberIds: string[];
  createdAt: number;
}

export interface SendResult {
  message: Message;
  runIds: string[];
}

export interface Inheritance {
  versionId: string;
  sourceVersionId: string;
  sourceName: string;
  decisions: string[];
  openIssues: string[];
  nextSteps: string[];
  handoffs: { sourceMessageId: string; sourceMemberId: string; targetMemberId: string; objective: string }[];
}

export interface VersionBoard {
  inheritances?: Inheritance[];
  acceptance?: Acceptance[];
  waveProgress?: WaveProgress[];
  clarification?: Clarification | null;
  gitBindings?: Record<string, VersionGitBinding>;
  gitReleases?: Record<string, GitReleaseReceipt>;
  nextSuggestion?: { versionId: string; runId: string; name: string; reason: string } | null;
  activeVersionId?: string | null;
  conflictVersionIds?: string[];
  canManage?: boolean;
  git: GitSnapshot;
  versions: ProjectVersion[];
  waves: Wave[];
  askingVersionId?: string | null;
  adminMemberId?: string | null;
  /** Workspace used for Git tag timeline (version rows stay per-group). */
  workspacePath?: string;
  /** Other project groups sharing that workspace. */
  workspaceSharedWith?: string[];
}

 // === Project Management ===
 
 export interface RoadmapItem {
   id: string;
   groupId: string;
   title: string;
   description: string;
   status: string;
   priority: string;
   targetDate: string | null;
   sortOrder: number;
   createdAt: number;
 }
 
 export interface Feature {
   id: string;
   groupId: string;
   title: string;
   description: string;
   status: string;
   priority: string;
   area: string;
   assigneeMemberId: string | null;
   targetRoadmapItemId: string | null;
   sortOrder: number;
   createdAt: number;
   updatedAt: number;
 }
 
 export interface FeatureTask {
   id: string;
   featureId: string;
   title: string;
   done: boolean;
   sortOrder: number;
   createdAt: number;
 }
 
 export interface RoadmapState {
   groupId: string;
   items: RoadmapItem[];
   features: Feature[];
   tasks: FeatureTask[];
 }

export interface RoadmapOrchestration {
  id: string;
  groupId: string;
  roadmapItemId: string;
  status: string;
  cursorFeatureId: string | null;
  cursorTaskId: string | null;
  currentRunId: string | null;
  errorMessage: string | null;
  createdAt: number;
  updatedAt: number;
}
 
 export interface CreateRoadmapItemInput {
   groupId: string;
   title: string;
   description?: string;
   status?: string;
   priority?: string;
   targetDate?: string;
 }
 
 export interface UpdateRoadmapItemInput {
   title?: string;
   description?: string;
   status?: string;
   priority?: string;
   targetDate?: string;
   sortOrder?: number;
 }
 
 export interface CreateFeatureInput {
   groupId: string;
   title: string;
   description?: string;
   status?: string;
   priority?: string;
   area?: string;
   assigneeMemberId?: string;
   targetRoadmapItemId?: string;
 }
 
 export interface UpdateFeatureInput {
   title?: string;
   description?: string;
   status?: string;
   priority?: string;
   area?: string;
   assigneeMemberId?: string;
   targetRoadmapItemId?: string;
   sortOrder?: number;
 }
 
 export interface CreateFeatureTaskInput {
   featureId: string;
   title: string;
 }
 
 export interface UpdateFeatureTaskInput {
  title?: string;
  done?: boolean;
  sortOrder?: number;
}

// === Shared Memory: Experiences ===

export interface Experience {
  id: string;
  groupId: string;
  sourceMemberId: string;
  title: string;
  content: string;
  tags: string;
  createdAt: number;
  updatedAt: number;
}

export interface SaveExperienceInput {
  groupId: string;
  /** Tauri 模式使用；Web 模式由服务端从登录令牌取用户身份 */
  sourceMemberId: string;
  title: string;
  content: string;
  tags?: string;
}

// === Logs ===

export type LogLevel = "debug" | "info" | "warn" | "error";

export interface LogEntry {
  id: string;
  level: string;
  source: string;
  message: string;
  details: string | null;
  createdAt: number;
}

export interface LogQueryFilter {
  limit?: number;
  offset?: number;
  level?: LogLevel;
  source?: string;
  since?: number;
}

/** 检查更新结果（桌面端设置→更新）。 */
export interface UpdateCheckResult {
  enabled: boolean;
  currentVersion: string;
  latestVersion?: string | null;
  hasUpdate: boolean;
  notes?: string | null;
  downloadUrl?: string | null;
  sha256?: string | null;
  error?: string | null;
}

// === 群组级 Goal（P3 自治循环） ===

export type GoalStatus =
  | "awaiting_acceptance"
  | "draft"
  | "active"
  | "paused"
  | "awaiting_approval"
  | "completed"
  | "aborted";

export type GoalRoundVerdict = "progress" | "no_progress" | "failed" | "goal_met";

export type GoalStopReason =
  | "goal_met"
  | "rounds_exhausted"
  | "wall_time_exhausted"
  | "tokens_exhausted"
  | "no_progress"
  | "consecutive_failures"
  | "aborted_by_human";

export interface GoalBudget {
  maxRounds: number;
  maxWallTimeMs: number;
  maxTokens: number;
  maxNoProgressRounds: number;
  maxConsecutiveFailures: number;
}

export interface GoalRound {
  index: number;
  evidence?: string[];
  verdict: GoalRoundVerdict;
  tokensUsed: number;
  finishedAt: number;
  summary: string;
}

export interface GoalAcceptanceInput {
  goalId: string;
  decisionId: string;
  decision: "accept" | "return";
}

export type GoalPriority = "high" | "normal" | "low";

export interface GoalStep {
  roundIndex: number;
  plan: string;
  priority: GoalPriority;
  action: "plan" | "assign" | "retry" | "reassign";
  memberId?: string | null;
  instruction?: string | null;
  runId?: string | null;
  status: "planned" | "running" | "completed" | "failed" | "cancelled";
  summary?: string | null;
}

export type GoalChange = "pause" | "resume" | "revise" | "abort";

export interface GoalProposal {
  action: GoalChange;
  decisionId: string;
  canApply: boolean;
  plan: string;
  objective?: string | null;
  criteria?: string | null;
  constraints?: string | null;
}

export interface GoalRevision {
  at: number;
  action: GoalChange;
  objective: string;
  plan: string;
  criteria: string;
  constraints: string;
}

export interface GoalChangeInput {
  goalId: string;
  decisionId: string;
  decision: "apply" | "reject";
}

export interface Goal {
  brief?: {
    plan: string;
    criteria: string;
    constraints: string;
    proposal?: GoalProposal | null;
    history: GoalRevision[];
  } | null;
  work?: { plan: string; priority: GoalPriority; history: GoalStep[] } | null;
  id: string;
  versionId?: string | null;
  inFlightRunId?: string | null;
  acceptance?: { decisionId: string; roundIndex: number; evidence: string[] } | null;
  pauseReason?: string | null;
  groupId: string;
  objective: string;
  budget: GoalBudget;
  status: GoalStatus;
  createdAt: number;
  startedAt: number | null;
  rounds: GoalRound[];
  stopReason: GoalStopReason | null;
  requireApprovalEachRound: boolean;
  autoAdvance: boolean;
}

export interface CreateGoalInput {
  groupId: string;
  versionId?: string;
  objective: string;
  budget?: GoalBudget;
  requireApprovalEachRound?: boolean;
  autoAdvance?: boolean;
}
