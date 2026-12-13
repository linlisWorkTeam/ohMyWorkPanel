import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { FormEvent, KeyboardEvent, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type PointerEvent } from "react";
import { api, getAuthToken, requiresAuth, setAuthToken, webAccounts } from "./api";
import { LeaveGroup } from "./groups/LeaveGroup";
import { ArchiveControl, ArchivedNotice } from "./groups/ArchiveControl";
import { ArchivedRuns } from "./groups/ArchivedRuns";
import { ArchivedAccess } from "./groups/ArchivedAccess";
import { GroupAvatar, GroupDirectory, useGroupDirectory } from "./groups/GroupProfileSettings";
import { projectGroup } from "./groups/groupProfiles";
import { MemberProfiles, useGroupProfiles } from "./accounts/MemberProfile";
import { watchDepartures } from "./groups/departure";
import { deletionHandler } from "./groups/groupDeletion";
import {
  BOTTOM_THRESHOLD_PX,
  firstUnreadIndex,
  formatQuotePrefix,
  isNearBottom,
  messagesForDisplay,
  type ReplyQuote,
} from "./chat/chatUi";
import "./chat/replies.css";
import { DesktopGuide, DesktopUsername } from "./accounts/desktopSetup";
import { GuideNextStep } from "./accounts/AgentSetup";
import { bootSession } from "./shell/bootSession";
import { PreviewWorkbench } from "./design/PreviewWorkbench";
import { dispatchChatEvent, type ChatEventBridgeDeps } from "./chat/chatEventBridge";
import { checkWorkerMentions, currentMentionQuery, findMentionedMemberIds } from "./chat/mentions";
import { defaultModelForAdapter, modelsForAdapter, applyAgentModelsPayload } from "./agents/agentModels";
import {
  CONNECTER_REMOTE_ADAPTER,
  FALLBACK_CLI_ADAPTERS,
  buildAgentAdapterPayload,
  mergeCliAdapters,
  type CliAdapterOption,
} from "./agents/adaptersCatalog";
import { editableCliLimits, type SetCliLimits } from "./members/cliLimits";
import { checkedPanelToolInput, editablePanelTools, type SetPanelTools } from "./members/panelTools";
import type { SetEffort } from "./members/effort";
import { acceptsMemberKey, applyMemberConfig, createMemberWriter, editableCli, hasActiveWork, isLocalAgent,
  memberConfigKey, type SwitchCli } from "./members/memberCli";
import { createAdminSetter, protectedAdmin } from "./members/projectAdmin";
import { availableMember, canSubmitUserMember, chatbotSlotTaken, memberRosterAction, type UserAddMode } from "./members/memberForm";
import { createWorkerRemoval } from "./members/retirement";
import { CloudStartup } from "./accounts/CloudStartup";
import type { CloudAuth } from "./accounts/cloudSetup";
import { AuthScreen } from "./accounts/AuthScreen";
import { InvitationManager, type InvitationWindow } from "./accounts/InvitationManager";
import { InviteLanding, parseInviteTokenFromPath } from "./accounts/InviteLanding";
import { detectMemoryPressure, formatHeartbeatLabel } from "./observability/heartbeatPolicy";
import {
  bumpUnread,
  clearUnread,
  formatUnreadBadge,
  sortGroupsForSidebar,
} from "./groups/groupListSort";
import { subscribeWsLinkState } from "./observability/realtimeWs";
import { releasingBannerText, type WsLinkState } from "./observability/releasingState";
import type { MetricsSample } from "./types";
import {
  INITIAL_VISIBLE_MESSAGES,
  OLDER_PAGE_SIZE,
  mergeHotWithOlder,
  nextVisibleCount,
  prependOlderMessages,
  shouldLoadOlderOnScroll,
  sliceVisibleMessages,
} from "./chat/messageHistory";
import { loadAuthUser, resolveSenderMemberId, saveAuthUser, type AuthUser } from "./accounts/authSession";
import { ButtonGroup, FormField, Modal, Toast, UiButton, useAppFrame, CONCEDE_RIGHT } from "./components/ui";
import { loadSendKeyMode, saveSendKeyMode, sendKeyHint, shouldSendOnKey, type SendKeyMode } from "./chat/sendKey";
import type { ChatEvent, ExtensionStatus, Group, GroupState, Member, PresetRole, RuntimeSettings, TaskRun } from "./types";
import { Avatar, Status, TypingIndicator, RunQueuePane, EmptyHome } from "./components/furniture";
import { RightDockHost } from "./components/RightDockHost";
import { Shell } from "./shell/Shell";
import { QueueBar } from "./chat/QueueBar";
import { CollaborationHelp } from "./chat/MessageCards";
import type { QueueCommand } from "./chat/QueuePanel";
import { activeRequests, canDecide, mayManageQueue, runRoute } from "./chat/queueAccess";
import { ChatTranscript } from "./shell/ChatTranscript";
import { Composer } from "./shell/Composer";
import { Roster } from "./shell/Roster";
import { useGoalBar } from "./hooks/useGoalBar";
import { clearComposerDraft, composerDraftKey, useComposerDraft } from "./hooks/useComposerDraft";
import { Brand, ThemeSwitcher, HeaderThemePop } from "./theme";
import { PHASE_LABEL, readError } from "./components/uiShared";
import { ExperiencePanel } from "./observability/ExperiencePanel";
import { LogsPanel } from "./observability/LogsPanel";
import { CreateGroupForm } from "./groups/CreateGroupForm";
import { ExtensionPanel } from "./extensions/ExtensionPanel";
import { DeliveryPage } from "./workflow/DeliveryPage";
import { VersionScope } from "./workflow/VersionScope";
import WaitingRequests, { type VersionBlock } from "./workflow/WaitingRequests";
import { versionActor, versionSendError } from "./workflow/versionOwnership";
import { resolveSceneView, openSceneGroupScope } from "./scene/host";
import type { SceneViewProps } from "./scene/SceneView";
import { GoalStrip, GoalWorkspace } from "./goals/GoalStrip";
import { pendingChange, projectGoals } from "./goals/goalState";
import { useGoalList } from "./goals/useGoalList";
import { ObservabilityPage } from "./observability/ObservabilityPage";
import { MemberDetail } from "./members/MemberDetail";
import { RunDetails } from "./members/RunDetails";
import { ExtensionsPage } from "./extensions/ExtensionsPage";
import { SettingsPage } from "./settings/SettingsPage";
import { GroupNavigation, type GroupNavItem } from "./shell/GroupNavigation";
import { GroupSettingsView } from "./groups/GroupSettingsView";
import { AgentConfigView } from "./agents/AgentConfigView";
import {
  collectExtensionTabViews,
  parseExtMainView,
} from "./extensions/extensions";
import {
  buildLiveMentionMessage,
  messageToPlainText,
  resolveLiveResponder,
} from "./extensions/liveBridge";
import {
  cancelHoldRecording,
  combineComposerAndTranscript,
  playAudioBase64,
  secureMicAvailable,
  startHoldRecording,
  stopHoldRecordingToWav,
  sttViaProxy,
  ttsPlaybackViaProxy,
} from "./extensions/liveVoice";
import { listContributions } from "./contrib/registry";
import { readDockGeom, writeDockGeom, type DockGeom } from "./contrib/dockGeom";
import { SLASH_COMMANDS } from "./contrib/slash";
import type { UiContribution } from "./contrib/types";

type NewMember = {
  kind: "agent" | "user" | "chatbot";
  displayName: string;
  roleDescription: string;
  adapter: string;
  executablePath: string;
  chatbotProvider: "opencode-go" | "deepseek" | "custom";
  apiKey: string;
  apiUrl: string;
  model: string;
  connecterBaseUrl: string;
  connecterEnv: string;
  connecterGroupRef: string;
  connecterTargetSubjectId: string;
  connecterBearer: string;
  loginUsername: string;
  loginPassword: string;
  userAddMode: UserAddMode;
  existingAuthUserId: string;
};
type Session = "checking" | "login" | "ready" | "retry";
const emptyMember: NewMember = {
  kind: "agent", displayName: "", roleDescription: "", adapter: "mock", executablePath: "",
  chatbotProvider: "opencode-go", apiKey: "", apiUrl: "", model: "",
  connecterBaseUrl: "", connecterEnv: "canary", connecterGroupRef: "",
  connecterTargetSubjectId: "", connecterBearer: "",
  loginUsername: "", loginPassword: "",
  userAddMode: "create", existingAuthUserId: "",
};
/** chatbot provider → adapter 键（DeepSeek 官方 / OpenCode Go / 自定义）。 */
function chatbotAdapterFor(provider: "opencode-go" | "deepseek" | "custom"): string {
  if (provider === "deepseek") return "chatbot-deepseek";
  if (provider === "custom") return "chatbot-custom";
  return "chatbot-opencode-go";
}
/** DeepSeek Harness Web UI 默认地址（`dsh web`，默认 :3080）。可手动改成实际端口。 */
const DSH_WEB_URL = "http://127.0.0.1:3080";

// Value-bind wrappers: some production minifiers drop JSX-only named imports
// from this large module (`jsx(Brand)` stays a global → empty #root on :8081).
function BrandMark() {
  const Cmp = Brand;
  return <Cmp />;
}
function RuntimeThemeSwitcher() {
  const Cmp = ThemeSwitcher;
  return <Cmp />;
}
function RuntimeHeaderThemePop(props: { open: boolean; onPick: () => void }) {
  const Cmp = HeaderThemePop;
  return <Cmp {...props} />;
}

/**
 * 场景槽位：通过前端内核取用 `svc.scene` 提供的视图。
 * 每个群通过 `ctx.fork()` 开一个独立作用域（群专属房间配置），卸载即释放。
 * 插件缺失/装载失败时给出提示，不影响聊天等既有视图（fail-open）。
 */
function SceneSlot({ groupId, ...props }: SceneViewProps & { groupId: string }) {
  const View = resolveSceneView();
  const [roomSeed, setRoomSeed] = useState(0);

  useEffect(() => {
    const scope = openSceneGroupScope(groupId);
    if (!scope) return;
    setRoomSeed(scope.roomSeed);
    return () => scope.dispose();
  }, [groupId]);

  if (!View) {
    return (
      <div className="scene-empty" role="status">
        场景插件未装载，已回退到聊天视图。
      </div>
    );
  }
  return <View {...props} roomSeed={roomSeed} />;
}

export function App({ loginNotice = null, onSignOut, resetWorkspace, afterDeparture }: {
  resetWorkspace?: () => void;
  afterDeparture?: boolean;
  loginNotice?: string | null;
  onSignOut?: (notice: string | null) => void;
} = {}) {
  const desktopUsername = useContext(DesktopUsername);
  const guide = useContext(DesktopGuide);
  const canCreateProject = guide?.access !== "chat";
  const [inviteToken, setInviteToken] = useState(() =>
    requiresAuth && typeof window !== "undefined" ? parseInviteTokenFromPath(window.location.pathname) : null);
  // Web: never enter main UI until bootstrap succeeds; stale localStorage token → login.
  const [session, setSession] = useState<Session>(() => (requiresAuth ? "checking" : "ready"));
  const [rawGroups, setGroups] = useState<Group[]>([]);
  const [groupsLoaded, setGroupsLoaded] = useState(false);
  const [onlineUserIds, setOnlineUserIds] = useState<Set<string>>(() => new Set());
  const [rawCurrent, setCurrent] = useState<GroupState | null>(null);
  const directory = useGroupDirectory(api, session === "ready" && groupsLoaded, rawGroups);
  const groups = useMemo(() => rawGroups.map(group => projectGroup(group, directory.profiles)), [rawGroups, directory.profiles]);
  // The list may reveal an archive on reconnect before the full group response arrives.
  const archivedInList = rawGroups.some(g => g.id === rawCurrent?.group.id && g.archived);
  const current = useMemo(() => {
    if (!rawCurrent) return null;
    const source = archivedInList && !rawCurrent.group.archived ? { ...rawCurrent.group, archived: true } : rawCurrent.group;
    const group = projectGroup(source, directory.profiles);
    return group === rawCurrent.group ? rawCurrent : { ...rawCurrent, group };
  }, [rawCurrent, archivedInList, directory.profiles]);
  const [composer, setComposer] = useState("");
  const [error, setError] = useState<string | null>(loginNotice);
  const [invitation, setInvitation] = useState<InvitationWindow | null>(null);
  useEffect(() => {
    setInvitation(null);
    setShowAddMember(false);
    setNewMember(emptyMember);
    setJoinableUsers([]);
  }, [current?.group.id, current?.group.archived]);
  const [showCreate, setShowCreate] = useState(false);
  const [showMembers, setShowMembers] = useState(() =>
    typeof window === "undefined" || window.matchMedia("(min-width: 1081px)").matches,
  );
  const [rightPanelTab, setRightPanelTab] = useState("core.members");
  const [selectedRunId, setSelectedRunId] = useState<string | null>(null);
  const [selectedMemberId, setSelectedMemberId] = useState<string | null>(null);
  const [detailInner, setDetailInner] = useState<"home" | "experiences" | "logs">("home");
  const [quote, setQuote] = useState<ReplyQuote | null>(null);
  useEffect(() => setQuote(null), [current?.group.id]);
  const allMessages = useMemo(
    () => messagesForDisplay(current?.messages ?? [], current?.members ?? [], current?.reworks, current?.runs),
    [current?.messages, current?.members, current?.reworks, current?.runs],
  );
  const [dock, setDock] = useState<DockGeom>(() => readDockGeom());
  const unreadJumpRef = useRef(0);
  const [requestedView, setMainView] = useState<string>("chat");
  const archived = !!current?.group.archived;
  const mainView = archived && ["extensions", "dsh"].includes(requestedView) ? "chat" : requestedView;
  useEffect(() => {
    if (!archived) return;
    setShowArchived(true);
    setSelectedMemberId(null);
    setQuote(null);
    setVersionBlock(null);
  }, [archived, current?.group.id]);
  const previewDesign = (() => {
    if (typeof window === "undefined") return false;
    const params = new URLSearchParams(window.location.search);
    const design = params.get("design");
    if (design === "1105") return true;
    if (design === "legacy" || params.get("legacy") === "1") return false;
    return window.localStorage.getItem("omwp.design") !== "legacy";
  })();
  const [versionBlock, setVersionBlock] = useState<VersionBlock | null>(null);
  const [extensions, setExtensions] = useState<ExtensionStatus[]>([]);
  const [extTogglingId, setExtTogglingId] = useState<string | null>(null);
  const [showArchived, setShowArchived] = useState(false);
  const [sendKeyMode, setSendKeyMode] = useState<SendKeyMode>(() => loadSendKeyMode());
  const [authUser, setAuthUser] = useState<AuthUser | null>(() => (!requiresAuth || getAuthToken()) ? loadAuthUser() : null);
  const isAdmin = authUser ? authUser.isAdmin === true : !requiresAuth;
  const profiles = useGroupProfiles(webAccounts, session === "ready" ? current?.group.id : undefined, authUser?.userId,
    !requiresAuth || authUser ? api : undefined);
  const [showAddMember, setShowAddMember] = useState(false);
  const [newMember, setNewMember] = useState<NewMember>(emptyMember);
  const [joinableUsers, setJoinableUsers] = useState<{ id: string; username: string }[]>([]);
  const [ocrRunning, setOcrRunning] = useState(false);
  const [ocrPasting, setOcrPasting] = useState(false);
  const [presetRoles, setPresetRoles] = useState<PresetRole[]>([]);
  const [cliAdapters, setCliAdapters] = useState<CliAdapterOption[]>(FALLBACK_CLI_ADAPTERS);
  const [settings, setSettings] = useState<RuntimeSettings | null>(null);
  const [manifestUrl, setManifestUrl] = useState(() => localStorage.getItem("updateManifestUrl") ?? "");
  const [updateMsg, setUpdateMsg] = useState<string | null>(null);
  const [updating, setUpdating] = useState(false);
  const [updatingNow, setUpdatingNow] = useState(false);
  const [updateNotice, setUpdateNotice] = useState<import("./types").UpdateCheckResult | null>(null);
  // 启动就绪后自动检查一次更新（有清单 URL 且未忽略该版本时才弹窗），并每小时复查一次。
  // ⚠️ 必须位于 auth early-return 之前（React #310：不得在 return 后调用 hooks）。
  useEffect(() => {
    if (session !== "ready") return;
    const run = () => {
      const url = localStorage.getItem("updateManifestUrl") ?? "";
      void (async () => {
        try {
          const r = await api.checkForUpdate(url.trim() || undefined);
          if (r.hasUpdate && localStorage.getItem("updateIgnored") !== r.latestVersion) {
            setUpdateNotice(r);
          }
        } catch { /* 静默：网络异常不打扰 */ }
      })();
    };
    const timer = window.setTimeout(run, 2500);
    const interval = window.setInterval(run, 60 * 60 * 1000);
    return () => {
      window.clearTimeout(timer);
      window.clearInterval(interval);
    };
  }, [session]);
  const runUpdateCheck = async () => {
    setUpdating(true);
    setUpdateMsg(null);
    try {
      localStorage.setItem("updateManifestUrl", manifestUrl.trim());
      const r = await api.checkForUpdate(manifestUrl.trim() || undefined);
      if (!r.enabled) {
        setUpdateMsg(r.error ? `未找到可用更新源：${r.error}` : "未找到可用更新源（可填写自定义清单 URL）。");
      } else if (r.error) {
        setUpdateMsg(r.error);
      } else if (r.hasUpdate) {
        setUpdateMsg(`发现新版本 ${r.latestVersion}（当前 ${r.currentVersion}）${r.notes ? `：${r.notes}` : ""}`);
        if (localStorage.getItem("updateIgnored") !== r.latestVersion) setUpdateNotice(r);
      } else {
        setUpdateMsg(`已是最新版本（${r.currentVersion}）。`);
      }
    } catch (reason) {
      setUpdateMsg(readError(reason));
    } finally {
      setUpdating(false);
    }
  };
  // 一键更新：下载（sha256 校验）→ 自动关闭应用并静默安装到 %LOCALAPPDATA%\ohMyWorkPanel
  const startUpdate = async (r: import("./types").UpdateCheckResult) => {
    if (!r.downloadUrl || updatingNow) return;
    setUpdatingNow(true);
    try {
      const path = await api.downloadUpdate(r.downloadUrl, r.sha256 ?? null);
      await api.exitAndInstall(path); // 应用随即退出，安装器独立进程接管
    } catch (reason) {
      setUpdatingNow(false);
      setError(readError(reason));
    }
  };
  const [, setAgentCfgImported] = useState(false);
  const [wsLink, setWsLink] = useState<{ state: WsLinkState; elapsedMs: number }>({
    state: "connected",
    elapsedMs: 0,
  });
  const [metrics, setMetrics] = useState<MetricsSample | null>(null);
  const [pageFocused, setPageFocused] = useState(
    () => typeof document === "undefined" || document.visibilityState === "visible",
  );
  const [sending, setSending] = useState(false);
  const [configuring, setConfiguring] = useState<ReadonlySet<string>>(new Set());
  const [writeMember] = useState(() => createMemberWriter(setConfiguring));
  const [adminBusy, setAdminBusy] = useState(false);
  const [submitRemoval] = useState(() => createWorkerRemoval(api));
  const [submitAdmin] = useState(() => createAdminSetter(api.setAdmin, setAdminBusy));
  const [detecting, setDetecting] = useState<string | null>(null);
  const [mentionIndex, setMentionIndex] = useState(0);
  const [slashOpen, setSlashOpen] = useState(false);
  const messageListRef = useRef<HTMLDivElement | null>(null);
  const stickToBottom = useRef(true);
  const forceScrollGroupId = useRef<string | null>(null);
  const composerRef = useRef<HTMLTextAreaElement | null>(null);
  const [voiceHolding, setVoiceHolding] = useState(false);
  const [voiceBusy, setVoiceBusy] = useState(false);
  const [playingMessageId, setPlayingMessageId] = useState<string | null>(null);
  const playingAudioRef = useRef<HTMLAudioElement | null>(null);
  const holdActiveRef = useRef(false);
  const currentGroupIdRef = useRef<string | undefined>(undefined);
  const [showJumpBottom, setShowJumpBottom] = useState(false);
  const [newSinceScroll, setNewSinceScroll] = useState(0);
  const [summaryOpen, setSummaryOpen] = useState(true);
  const seenMessagesRef = useRef(0);
  const [visibleCount, setVisibleCount] = useState(INITIAL_VISIBLE_MESSAGES);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const [hasMoreOlder, setHasMoreOlder] = useState(false);
  const loadingOlderRef = useRef(false);
  const closeMembers = useCallback(() => setShowMembers(false), []);
  const frame = useAppFrame({ rightOpen: showMembers, onRightClose: closeMembers });
  // The selection changes before markGroupRead/getGroupState resolve. A late
  // response must not switch the composer back, even after A → B → A.
  const selectionVersion = useRef(0);
  const snapshots = useRef({ requested: 0, applied: 0 });

  // P1: composer 草稿按群持久化（localStorage；草稿/几何不进 DB）
  const draftKey = previewDesign ? undefined : composerDraftKey(current?.group.id, requiresAuth, authUser?.userId);
  useComposerDraft(draftKey, composer, setComposer);

  // P2: goal bar——把当前版本/Wave 上移成 chat 视图常驻条（仅项目群）
  const [goalBar, acceptBoard] = useGoalBar(current?.group, mainView, current?.versionBindings);
  const adminInAsk = !!goalBar?.adminInAsk;
  const goals = useGoalList(current?.group.id, authUser?.userId, archived);

  const scrollMessagesToBottom = (force = false) => {
    const node = messageListRef.current;
    if (!node) return;
    if (!force && !stickToBottom.current) return;
    const apply = () => {
      node.scrollTop = node.scrollHeight;
      stickToBottom.current = true;
      setShowJumpBottom(false);
    };
    apply();
    requestAnimationFrame(apply);
  };

  const refresh = async (groupId: string | null | undefined = current?.group.id) => {
    if (!groupId || groupId !== currentGroupIdRef.current) return;
    const version = selectionVersion.current;
    // A delayed pre-removal snapshot must not restore a worker after the terminal run event.
    const snapshot = ++snapshots.current.requested;
    const state = await api.getGroupState(groupId);
    if (version !== selectionVersion.current || groupId !== state.group.id || snapshot < snapshots.current.applied) return;
    snapshots.current.applied = snapshot;
    setCurrent((prev) => {
      if (!prev || prev.group.id !== state.group.id) {
        setVisibleCount(INITIAL_VISIBLE_MESSAGES);
        setHasMoreOlder(Boolean(state.messagesHasMore));
        return state;
      }
      const merged = mergeHotWithOlder(prev.messages, state.messages);
      setHasMoreOlder(Boolean(state.messagesHasMore));
      return { ...state, messages: merged };
    });
    setGroups((previous) => {
      const next = previous.some((group) => group.id === state.group.id)
        ? previous.map((group) => group.id === state.group.id ? state.group : group)
        : [state.group, ...previous];
      return next;
    });
  };

  const loadOlderMessages = async () => {
    if (!current || loadingOlderRef.current) return;
    const oldest = current.messages[0];
    if (!oldest) return;
    // First expand local hot buffer before hitting archive API.
    if (visibleCount < current.messages.length) {
      loadingOlderRef.current = true;
      setVisibleCount((c) => nextVisibleCount(c, current.messages.length));
      requestAnimationFrame(() => {
        loadingOlderRef.current = false;
      });
      return;
    }
    if (!hasMoreOlder) return;
    loadingOlderRef.current = true;
    setLoadingOlder(true);
    const list = messageListRef.current;
    const prevHeight = list?.scrollHeight ?? 0;
    const prevTop = list?.scrollTop ?? 0;
    try {
      const page = await api.listMessagesBefore(
        current.group.id,
        oldest.createdAt,
        oldest.id,
        OLDER_PAGE_SIZE,
      );
      setCurrent((prev) => {
        if (!prev || prev.group.id !== current.group.id) return prev;
        return { ...prev, messages: prependOlderMessages(prev.messages, page.messages) };
      });
      setHasMoreOlder(page.hasMore);
      setVisibleCount((c) => c + page.messages.length);
      requestAnimationFrame(() => {
        const node = messageListRef.current;
        if (!node) return;
        node.scrollTop = node.scrollHeight - prevHeight + prevTop;
      });
    } catch (reason) {
      setError(readError(reason));
    } finally {
      loadingOlderRef.current = false;
      setLoadingOlder(false);
    }
  };

  const goLogin = (message: string | null) => {
    setAuthToken(null);
    onSignOut?.(message);
  };

  useEffect(() => {
    if (requiresAuth && resetWorkspace && authUser?.userId && session === "ready") {
      return watchDepartures(authUser.userId, resetWorkspace);
    }
  }, [resetWorkspace, authUser?.userId, session]);

  useEffect(() => subscribeWsLinkState((state, elapsedMs) => setWsLink({ state, elapsedMs })), []);

  useEffect(() => {
    if (typeof document === "undefined") return;
    const onVis = () => setPageFocused(document.visibilityState === "visible");
    document.addEventListener("visibilitychange", onVis);
    return () => document.removeEventListener("visibilitychange", onVis);
  }, []);

  useEffect(() => {
    if (!(showMembers && rightPanelTab === "core.settings")) {
      setMetrics(null);
      return;
    }
    let cancelled = false;
    const pull = () => {
      void api.getMetricsLatest?.().then((m) => {
        if (!cancelled) setMetrics(m);
      }).catch(() => undefined);
    };
    pull();
    const t = window.setInterval(pull, 5000);
    return () => {
      cancelled = true;
      window.clearInterval(t);
    };
  }, [showMembers, rightPanelTab]);

  // Boot: no token → login; has token → bootstrap; failure → login.
  useEffect(() => {
    if (!requiresAuth) return;
    if (session !== "checking" || inviteToken) return;
    let disposed = false;
    void (async () => {
      const token = getAuthToken();
      if (!token) {
        if (!disposed) setSession("login");
        return;
      }
      try {
        await bootSession(
          {
            api: {
              verify: api.verify,
              bootstrap: api.bootstrap,
              listPresence: api.listPresence,
              getSettings: api.getSettings,
              getAgentModels: api.getAgentModels,
              getPresetRoles: api.getPresetRoles,
            },
            refresh,
            isDisposed: () => disposed,
            onUser: (user: AuthUser) => {
              saveAuthUser(user);
              setAuthUser(user);
            },
            onGroups: (groups: Group[]) => {
              setGroups(sortGroupsForSidebar(groups));
              setGroupsLoaded(true);
            },
            onOnline: (ids: string[]) => setOnlineUserIds(new Set(ids)),
            onFirstGroup: (groupId: string) => {
              if (disposed) return;
              currentGroupIdRef.current ??= groupId;
              forceScrollGroupId.current = groupId;
            },
            onFirstGroupLoaded: (groupId: string) => setGroups((prev) => clearUnread(prev, groupId)),
            onEmpty: () => {
              setCurrent(null);
              if (!afterDeparture && loadAuthUser()?.isAdmin) setShowCreate(true);
            },
            onSettings: setSettings,
            onModels: applyAgentModelsPayload,
            onPresetRoles: setPresetRoles,
            onReady: () => {
              setError(null);
              setSession("ready");
            },
          },
          { verify: true, presence: true, models: true },
        );
      } catch (reason) {
        if (disposed || getAuthToken() !== token) return;
        // A 401 already expires the token. A failed reload after leaving is retryable.
        if (afterDeparture) setSession("retry");
        else goLogin(readError(reason));
      }
    })();
    return () => { disposed = true; };
  }, [session, inviteToken]);

  const groupListVersion = useRef(0);
  const projectDeleted = useMemo(() => deletionHandler({
    web: requiresAuth, viewerId: authUser?.userId,
    selected: () => currentGroupIdRef.current,
    reset: () => {
      ++selectionVersion.current;
      ++groupListVersion.current;
      resetWorkspace?.();
    },
    forget: id => {
      ++groupListVersion.current;
      setGroups(previous => previous.filter(group => group.id !== id));
    },
  }), [authUser?.userId, resetWorkspace]);
  const groupDirectory = useMemo(() => ({
    ...directory, onDeleted: resetWorkspace && projectDeleted,
    refreshWorkspace: async (groupId: string) => {
      if (currentGroupIdRef.current !== groupId) return;
      // Discard pre-switch responses, then load the server's paths for every Agent.
      ++selectionVersion.current;
      await refresh(groupId);
    },
  }), [directory, projectDeleted, resetWorkspace]);
  const resyncAll = async () => {
    const version = ++groupListVersion.current;
    const boot = await api.bootstrap();
    if (version !== groupListVersion.current) return;
    // A deletion or revoked grant may have happened while the socket was offline.
    const authorized = new Set(boot.groups.map(g => g.id));
    for (const previous of rawGroups) {
      if (authorized.has(previous.id)) continue;
      projectDeleted(previous.id);
      if (previous.id === currentGroupIdRef.current) return;
    }
    setGroups(sortGroupsForSidebar(boot.groups));
    const gid = currentGroupIdRef.current ?? boot.groups[0]?.id;
    if (!gid) return;
    currentGroupIdRef.current ??= gid;
    await refresh(gid);
    try {
      const active = await api.listActiveRuns?.(gid);
      if (active) {
        setCurrent((prev) => {
          if (!prev || prev.group.id !== gid) return prev;
          const byId = new Map(prev.runs.map((r) => [r.id, r]));
          for (const r of active) byId.set(r.id, r);
          return { ...prev, runs: [...byId.values()] };
        });
      }
    } catch {
      /* optional */
    }
  };

  const bridgeDepsRef = useRef<ChatEventBridgeDeps | null>(null);
  bridgeDepsRef.current = {
    getActiveGroupId: () => currentGroupIdRef.current ?? null,
    setOnline: setOnlineUserIds,
    bumpUnread: (groupId: string) => setGroups((prev) => bumpUnread(prev, groupId, currentGroupIdRef.current)),
    setCurrent,
    refresh: (groupId?: string) => {
      // A reply can propose a change even for a paused goal, which has no polling timer.
      if (current && (!groupId || groupId === current.group.id) && projectGoals(current.group)) void goals.refresh();
      return refresh(groupId);
    },
    resync: async () => { profiles.refresh(); void directory.reload(); await resyncAll(); await goals.refresh(); },
    reportError: (reason: unknown) => setError(readError(reason)),
  };

  // Desktop bootstrap + event subscription (web bootstrap happens in checking phase).
  useEffect(() => {
    if (session !== "ready") return;
    let disposed = false;
    void (async () => {
      if (requiresAuth) return; // web already bootstrapped in checking phase
      try {
        await bootSession(
          {
            api: {
              bootstrap: async () => {
                const boot = await api.bootstrap();
                // Returning from setup should open the guide even if a newer chat exists.
                if (guide?.openGuide) {
                  boot.groups.sort((a, b) => Number(!!b.isSystem) - Number(!!a.isSystem));
                }
                return boot;
              },
              getSettings: api.getSettings,
              getPresetRoles: api.getPresetRoles,
            },
            refresh,
            isDisposed: () => disposed,
            onUser: () => undefined,
            onGroups: (groups: Group[]) => {
              setGroups(groups);
              setGroupsLoaded(true);
            },
            onOnline: () => undefined,
            onFirstGroup: (groupId: string) => {
              if (disposed) return;
              currentGroupIdRef.current ??= groupId;
              forceScrollGroupId.current = groupId;
            },
            onFirstGroupLoaded: () => undefined,
            onEmpty: () => { if (!afterDeparture) setShowCreate(true); },
            onSettings: setSettings,
            onPresetRoles: setPresetRoles,
            onReady: () => undefined,
          },
          { verify: false, presence: false, models: false },
        );
      } catch (reason) {
        if (!disposed) setError(readError(reason));
      }
    })();
    const unlisten = listen<ChatEvent>("chat-event", (event) => {
      if (disposed) return;
      if (event.payload.kind === "group_deleted") {
        projectDeleted(event.payload.groupId, event.payload.userId);
        return;
      }
      const deps = bridgeDepsRef.current;
      if (event.payload.kind === "ws_reconnected") ++selectionVersion.current;
      if (event.payload.kind === "group_updated") {
        // A snapshot started before archival must not re-enable dispatch after this event.
        if (event.payload.groupId === currentGroupIdRef.current) ++selectionVersion.current;
        if (deps) void deps.resync().catch(deps.reportError);
        return;
      }
      if (requiresAuth && event.payload.kind.startsWith("member_")
        && (!event.payload.groupId || event.payload.groupId === currentGroupIdRef.current)) {
        profiles.refresh();
      }
      if (deps) dispatchChatEvent(event.payload, deps);
    });
    return () => { disposed = true; void unlisten.then((unsubscribe) => unsubscribe()); };
  }, [session]);

  // Must stay above any conditional return — hooks order cannot change across login/ready.
  useEffect(() => {
    if (!showCreate) return;
    let active = true;
    void api.getPresetRoles().then(
      roles => { if (active) setPresetRoles(roles); },
      () => { if (active) setPresetRoles([]); },
    );
    return () => { active = false; };
  }, [showCreate]);

  // Reset mention highlight whenever the suggestion set changes.
  const mentionQuery = currentMentionQuery(composer);
  useEffect(() => { setMentionIndex(0); }, [mentionQuery, current?.group.id]);

  // Scroll: enter group → last line; stick while near bottom on new content.
  const lastMessage = current?.messages[current.messages.length - 1];
  const lastKey = `${current?.group.id}:${current?.messages.length}:${lastMessage?.content.length ?? 0}:${mainView}`;
  useLayoutEffect(() => {
    if (mainView !== "chat") return;
    const groupId = current?.group.id;
    if (!groupId) return;
    const entering = forceScrollGroupId.current === groupId;
    const unread = unreadJumpRef.current;
    if (unread > 0 && current?.messages.length) {
      unreadJumpRef.current = 0;
      forceScrollGroupId.current = null;
      const idx = firstUnreadIndex(current.messages.length, unread);
      const id = current.messages[idx]?.id;
      const el = id ? messageListRef.current?.querySelector(`[data-msg-id="${CSS.escape(id)}"]`) : null;
      if (el) {
        el.scrollIntoView({ block: "center" });
        stickToBottom.current = false;
        return;
      }
    }
    if (entering) forceScrollGroupId.current = null;
    scrollMessagesToBottom(entering || stickToBottom.current);
  }, [lastKey, mainView, current?.group.id]);

  useEffect(() => {
    const len = current?.messages.length ?? 0;
    if (stickToBottom.current) {
      seenMessagesRef.current = len;
      setNewSinceScroll(0);
    } else {
      setNewSinceScroll(Math.max(0, len - seenMessagesRef.current));
    }
  }, [current?.messages.length, current?.group.id]);

  useEffect(() => {
    const groupId = current?.group.id;
    if (!groupId) return;
    try {
      setSummaryOpen(localStorage.getItem(`omwp.summary.${groupId}`) !== "0");
    } catch {
      setSummaryOpen(true);
    }
  }, [current?.group.id]);

  const toggleSummary = () => {
    setSummaryOpen((open) => {
      const next = !open;
      const groupId = current?.group.id;
      if (groupId) {
        try {
          localStorage.setItem(`omwp.summary.${groupId}`, next ? "1" : "0");
        } catch {
          /* ignore */
        }
      }
      return next;
    });
  };

  // Must stay above auth early returns — otherwise login→ready adds a hook and React #310 blanks the page.
  useEffect(() => {
    if (!showAddMember || !current || current.group.archived || newMember.kind !== "user" || newMember.userAddMode !== "link") {
      return;
    }
    let cancelled = false;
    void api.listJoinableUsers(current.group.id).then((users) => {
      if (!cancelled) setJoinableUsers(users);
    }).catch((reason) => {
      if (!cancelled) setError(readError(reason));
    });
    return () => { cancelled = true; };
  }, [showAddMember, current?.group.id, current?.group.archived, newMember.kind, newMember.userAddMode]);

  const reloadExtensions = async (groupId?: string) => {
    const id = groupId ?? current?.group.id;
    if (!id) return;
    try {
      setExtensions(await api.listGroupExtensions(id));
    } catch {
      setExtensions([]);
    }
  };

  useEffect(() => {
    if (!current?.group.id) {
      setExtensions([]);
      return;
    }
    void reloadExtensions(current.group.id);
  }, [current?.group.id]);

  // P2 键盘快捷键：⌘/Ctrl+1 左栏折叠轨、⌘/Ctrl+2 成员面板、Esc 关浮层
  // Must stay above auth early returns — login→ready must not add hooks (React #310).
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      const mod = event.ctrlKey || event.metaKey;
      if (mod && event.key === "1") { event.preventDefault(); frame.toggleLeft(); }
      else if (mod && event.key === "2") {
        event.preventDefault();
        setShowMembers((open) => !open);
      } else if (event.key === "Escape") {
        if (showCreate || showAddMember) event.preventDefault();
        setShowCreate(false);
        setShowAddMember(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [frame.toggleLeft, showCreate, showAddMember]);

  useEffect(() => {
    const check = () => {
      const w = frame.rootRef.current?.clientWidth ?? window.innerWidth;
      if (w < CONCEDE_RIGHT && dock.dockedId) {
        const next = { ...dock, dockedId: null };
        setDock(next);
        writeDockGeom(next);
      }
    };
    window.addEventListener("resize", check);
    check();
    return () => window.removeEventListener("resize", check);
  }, [dock, frame.rootRef]);

  useEffect(() => {
    let cancelled = false;
    void (api.listCliAdapters?.() ?? Promise.resolve(null))
      .then((rows) => {
        if (!cancelled) setCliAdapters(mergeCliAdapters(rows ?? undefined));
      })
      .catch(() => {
        if (!cancelled) setCliAdapters(FALLBACK_CLI_ADAPTERS);
      });
    return () => { cancelled = true; };
  }, []);

  const handleMessageScroll = () => {
    const node = messageListRef.current;
    if (!node) return;
    const near = isNearBottom(node.scrollTop, node.scrollHeight, node.clientHeight, BOTTOM_THRESHOLD_PX);
    stickToBottom.current = near;
    setShowJumpBottom(!near);
    if (near) {
      seenMessagesRef.current = current?.messages.length ?? 0;
      setNewSinceScroll(0);
    }
    if (shouldLoadOlderOnScroll(node.scrollTop) && !loadingOlderRef.current) {
      void loadOlderMessages();
    }
  };

  const selectGroup = (group: Group, initial?: GroupState) => {
    const version = ++selectionVersion.current;
    currentGroupIdRef.current = group.id;
    if (group.id !== current?.group.id) {
      setCurrent(initial ?? null);
      setVersionBlock(null);
      setQuote(null);
      setSelectedRunId(null);
      setSelectedMemberId(null);
    }
    const unread = group.unreadCount ?? 0;
    unreadJumpRef.current = unread;
    forceScrollGroupId.current = unread > 0 ? null : group.id;
    stickToBottom.current = true;
    setShowJumpBottom(false);
    setNewSinceScroll(0);
    seenMessagesRef.current = 0;
    setVisibleCount(INITIAL_VISIBLE_MESSAGES);
    setHasMoreOlder(false);
    setComposer("");
    setMainView("chat");
    setGroups((prev) => clearUnread(prev, group.id));
    void (async () => {
      try {
        await api.markGroupRead?.(group.id);
      } catch { /* getGroupState also marks read */ }
      try {
        if (version === selectionVersion.current) await refresh(group.id);
      } catch (reason) {
        if (version === selectionVersion.current) setError(readError(reason));
      }
    })();
  };

  if (inviteToken) {
    return (
      <InviteLanding
        token={inviteToken}
        onDone={() => {
          setInviteToken(null);
          setError(null);
          setSession("checking");
        }}
      />
    );
  }

  if (requiresAuth && session === "retry") {
    return <main className="auth-screen"><div className="auth-card">
      <p role="alert">群列表加载失败，登录会话仍保留。</p>
      <UiButton type="button" onClick={resetWorkspace}>重新加载</UiButton>
      <UiButton type="button" onClick={() => goLogin(null)}>退出登录</UiButton>
    </div></main>;
  }

  if (requiresAuth && session === "checking") {
    return <main className="auth-screen"><div className="auth-card"><BrandMark /><p className="auth-hint">正在检查登录状态…</p></div></main>;
  }

  if (requiresAuth && session === "login") {
    const acceptAuth = (result: CloudAuth) => {
      setAuthToken(result.token);
      const user: AuthUser = {
        userId: result.user_id,
        username: result.username,
        isAdmin: Boolean(result.isAdmin ?? result.is_admin),
      };
      saveAuthUser(user);
      setAuthUser(user);
      setError(null);
      setSession("checking");
    };
    return (
      <CloudStartup onAuthed={acceptAuth} onError={setError}>
        <AuthScreen error={error} onError={setError} onAuthed={acceptAuth} onPreview={setInviteToken} />
      </CloudStartup>
    );
  }

  const members = current?.members ?? [];
  const chatbotTaken = chatbotSlotTaken(current?.group, members);
  const isChatGroup = current?.group.groupKind === "chat";
  const isGuideGroup = guide && isChatGroup && current?.group.isSystem;
  const senderMemberId = current
    ? resolveSenderMemberId(members, current.group.ownerMemberId, authUser?.userId, isAdmin)
    : null;
  const versionMemberId = archived ? null : versionActor(members, requiresAuth ? authUser?.userId : "seed-user-root");
  const versionNotice = (text: string, clear: () => void) => {
    if (!current || archived || isChatGroup || current.group.isSystem) return null;
    const groupId = current.group.id;
    const content = quote ? formatQuotePrefix(quote.id) + text : text;
    const notice = versionBlock?.groupId === groupId && (!versionBlock.input || versionBlock.input.content === content)
      ? versionBlock : null;
    if (!versionMemberId && !notice) return null;
    const dismiss = () => setVersionBlock(value => value === versionBlock ? null : value);
    return (
      <WaitingRequests key={JSON.stringify([groupId, versionMemberId])} actor={versionMemberId}
        state={current} notice={notice} onDismiss={dismiss} onBoard={acceptBoard}
        onVersions={() => { dismiss(); setMainView("versions"); }}
        onStored={() => {
          dismiss();
          clearComposerDraft(draftKey);
          clear();
          setQuote(selected => selected === quote ? null : selected);
        }}
        onSent={() => refresh(groupId)}
      />
    );
  };
  const activeMembers = members.filter((member) => member.isActive);
  const available = activeMembers.filter(availableMember);
  const rosterHint = available
    .filter((m) => m.kind === "agent" || m.kind === "chatbot")
    .map((m) => m.displayName)
    .slice(0, 5)
    .join(" · ");
  const addMemberKind = chatbotTaken && newMember.kind === "chatbot" ? "agent" : newMember.kind;
  const isConnecterRemote = addMemberKind === "agent" && newMember.adapter === CONNECTER_REMOTE_ADAPTER.id;
  const activeGroups = sortGroupsForSidebar(groups.filter((g) => !g.archived));
  const archivedGroups = groups.filter((g) => g.archived);
  const mentionSuggestions = mentionQuery === null ? [] : available.filter((member) => member.displayName.toLowerCase().includes(mentionQuery.toLowerCase())).slice(0, 8);
  const visibleMessages = sliceVisibleMessages(allMessages, visibleCount);
  const totalHint = current?.messagesTotal ?? allMessages.length;

  const archiveApplied = (updated: Group) => {
    ++groupListVersion.current;
    if (updated.archived) setShowArchived(true);
    setGroups(prev => prev.map(g => g.id === updated.id ? { ...g, ...updated } : g));
    if (currentGroupIdRef.current !== updated.id) return;
    ++selectionVersion.current;
    // A restore response contains no task state. Keep the old snapshot read-only until refresh succeeds.
    if (updated.archived) {
      setCurrent(prev => prev?.group.id === updated.id ? { ...prev, group: { ...prev.group, ...updated } } : prev);
    }
    void refresh(updated.id).catch(reason => setError(readError(reason)));
  };
  const changeConfig = async (member: Member, write: () => Promise<Member>, target = member.adapter) => {
    if (!isAdmin || archived || !availableMember(member) || member.systemLocked ||
        member.groupId !== currentGroupIdRef.current || !members.some(m => m.id === member.id && m.adapter === member.adapter)) {
      throw new Error("成员或权限已变更，请刷新重试。");
    }
    if (isLocalAgent(member) && (!current || !editableCli(current.group, member) || hasActiveWork(current.runs, member))) {
      throw new Error("请等待该成员的任务结束，再更新 CLI 配置。");
    }
    const request = selectionVersion.current;
    const updated = await writeMember(member, target, write);
    if (request !== selectionVersion.current || currentGroupIdRef.current !== member.groupId) return;
    if (target !== member.adapter) ++selectionVersion.current;
    setCurrent(prev => prev?.group.id === member.groupId && !prev.group.archived
      ? { ...prev, members: prev.members.map(m => applyMemberConfig(m, member, updated)) } : prev);
  };
  const setCliLimits: SetCliLimits = (member, input) => {
    const target = current?.members.find(m => m.id === member.id);
    if (!isAdmin || !current || currentGroupIdRef.current !== member.groupId || !target ||
        target.adapter !== member.adapter || target.adapter !== input.expectedAdapter ||
        !editableCliLimits(current.group, target) || detecting === target.id || hasActiveWork(current.runs, target)) {
      throw new Error("当前无法更改 CLI 限制。");
    }
    return writeMember.exclusive(target, () => api.setMemberCliLimits(target.groupId, target.id, input));
  };
  const setPanelTools: SetPanelTools = (member, input) => {
    const target = current?.members.find(m => m.id === member.id);
    if (!isAdmin || !current || currentGroupIdRef.current !== member.groupId || !target ||
        target.kind !== member.kind || target.adapter !== member.adapter || !editablePanelTools(current.group, target) ||
        detecting === target.id || hasActiveWork(current.runs, target)) throw new Error("当前无法更改面板工具权限。");
    return writeMember.exclusive(target, () => api.setMemberPanelTools(target.groupId, target.id, checkedPanelToolInput(input, target)));
  };
  const setEffort: SetEffort = (member, input) => {
    if (!isAdmin || !current || currentGroupIdRef.current !== current.group.id ||
        !editableCli(current.group, member) || input.expectedAdapter !== member.adapter ||
        detecting === member.id || hasActiveWork(current.runs, member)) throw new Error("当前无法更改推理强度。");
    return writeMember.exclusive(member, () => api.setMemberEffort(member.groupId, member.id, input));
  };
  const switchCli: SwitchCli = async (member, input) => {
    if (!current || !editableCli(current.group, member) || member.adapter !== input.expectedAdapter ||
        detecting === member.id || hasActiveWork(current.runs, member)) throw new Error("当前无法切换 CLI。");
    await changeConfig(member, () => api.switchMemberCli(member.groupId, member.id, input), input.adapter);
  };
  const changeMemberModel = async (member: Member, model: string) => {
    try {
      await changeConfig(member, () => isLocalAgent(member)
        ? api.setMemberCliSetting(member.groupId, member.id, { expectedAdapter: member.adapter, field: "model", value: model || null })
        : api.updateMemberModel(member.id, model || null));
    } catch (reason) { setError(readError(reason)); }
  };
  const changeMemberApiKey = async (member: Member, apiKey: string) => {
    if (requiresAuth || !acceptsMemberKey(member)) return;
    try {
      await changeConfig(member, () => isLocalAgent(member)
        ? api.setMemberCliSetting(member.groupId, member.id, { expectedAdapter: member.adapter, field: "apiKey", value: apiKey || null })
        : api.setMemberApiKey(member.id, apiKey || null));
    } catch { setError("无法保存密钥，请检查适配器和权限。"); }
  };
  const changeMemberApiUrl = async (member: Member, apiUrl: string) => {
    if (requiresAuth || member.kind !== "chatbot") return;
    try {
      await changeConfig(member, () => api.setMemberApiUrl(member.id, apiUrl || null));
    } catch (reason) { setError(readError(reason)); }
  };
  const handleOcr = async () => {
    if (!isAdmin) return;
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: "图片", extensions: ["png", "jpg", "jpeg", "bmp", "gif", "tiff", "webp"] }]
      });
      if (typeof selected !== "string") return;
      setOcrRunning(true);
      const text = await api.ocrImage(selected);
      setComposer((prev) => prev + text);
      setError(null);
    } catch (reason) {
      setError(readError(reason));
    } finally {
      setOcrRunning(false);
    }
  };
  const handlePaste = async (event: React.ClipboardEvent<HTMLTextAreaElement>) => {
    const items = event.clipboardData?.items;
    if (!items) return;
    for (let i = 0; i < items.length; i++) {
      const item = items[i];
      if (item.type.startsWith("image/")) {
        event.preventDefault();
        const file = item.getAsFile();
        if (!file) continue;
        setOcrPasting(true);
        try {
          const reader = new FileReader();
          const base64 = await new Promise<string>((resolve, reject) => {
            reader.onload = () => resolve(reader.result as string);
            reader.onerror = () => reject(reader.error);
            reader.readAsDataURL(file);
          });
          const text = await api.ocrImageBase64(base64);
          if (text.trim()) setComposer((prev) => prev + text);
          setError(null);
        } catch (reason) {
          setError(readError(reason));
        } finally {
          setOcrPasting(false);
        }
        break;
      }
    }
  };

  const sendRequest = async (text: string, mentions = findMentionedMemberIds(text, activeMembers), knowledge = false) => {
    checkWorkerMentions(text, mentions, members);
    if (archived) throw new Error("本群已归档，不能发送消息。");
    const actor = knowledge ? versionMemberId : senderMemberId;
    if (!current || !actor) throw new Error(isAdmin ? "当前群缺少群主成员，无法发送" : "未找到你在本群的成员身份，无法发言");
    if (currentGroupIdRef.current !== current.group.id) throw new Error("正在切换群，请稍后再发送");
    const attempt = selectionVersion.current;
    const groupId = current.group.id;
    const body = !knowledge && quote ? formatQuotePrefix(quote.id) + text : text;
    try {
      await api.sendMessage(groupId, actor, body, mentions);
      if (!knowledge && attempt === selectionVersion.current) setVersionBlock(null);
    } catch (reason) {
      const message = versionSendError(reason);
      if (!knowledge && attempt === selectionVersion.current) setVersionBlock(message ? {
        groupId, message,
        input: message.includes("没有活动版本") && actor === versionMemberId
          ? { senderMemberId: actor, content: body, mentionMemberIds: mentions } : undefined,
      } : null);
      throw reason;
    }
    if (!knowledge) setQuote((selected) => selected === quote ? null : selected);
    if (currentGroupIdRef.current === current.group.id) {
      await refresh(current.group.id).catch((reason) => setError(readError(reason)));
    }
  };

  const send = async () => {
    if (archived || !current || !composer.trim() || sending) return;
    setSending(true);
    try {
      await sendRequest(composer);
      if (currentGroupIdRef.current === current.group.id) setComposer(value => value === composer ? "" : value);
    } catch (reason) {
      if (!versionSendError(reason)) setError(readError(reason));
    }
    finally { setSending(false); composerRef.current?.focus(); }
  };

  /** Doubao mode B: release → STT → append draft → send (with Live @responder when present). */
  const sendVoiceTranscript = async (transcript: string) => {
    if (archived || !current || !senderMemberId || voiceBusy || sending) return;
    const combined = combineComposerAndTranscript(composer, transcript);
    if (!combined) return;
    const responder = resolveLiveResponder(current.group, members);
    const { content, mentionIds } = buildLiveMentionMessage(combined, responder);
    const mentionSet = new Set([
      ...mentionIds,
      ...findMentionedMemberIds(content, activeMembers),
    ]);
    setComposer("");
    setSending(true);
    try {
      await sendRequest(content, [...mentionSet]);
    } catch (reason) {
      setComposer(combined);
      setError(readError(reason));
    } finally {
      setSending(false);
      composerRef.current?.focus();
    }
  };

  const onHoldTalkStart = (event: PointerEvent<HTMLButtonElement>) => {
    event.preventDefault();
    if (!liveReady || voiceBusy || sending || !current || holdActiveRef.current) return;
    if (!secureMicAvailable()) {
      setError("按住说话需要 HTTPS 或 localhost（当前无法访问麦克风）");
      return;
    }
    const target = event.currentTarget;
    target.setPointerCapture(event.pointerId);
    holdActiveRef.current = true;
    setVoiceHolding(true);
    void startHoldRecording().catch((reason) => {
      holdActiveRef.current = false;
      setVoiceHolding(false);
      setError(readError(reason));
    });
  };

  const onHoldTalkEnd = () => {
    if (!holdActiveRef.current) return;
    holdActiveRef.current = false;
    setVoiceHolding(false);
    if (!current) {
      cancelHoldRecording();
      return;
    }
    setVoiceBusy(true);
    void (async () => {
      try {
        const wav = await stopHoldRecordingToWav();
        if (!wav) return;
        const stt = await sttViaProxy(current.group.id, wav);
        if (stt.error) throw new Error(stt.error);
        const text = (stt.text ?? "").trim();
        if (!text) {
          setError("未识别到语音内容");
          return;
        }
        await sendVoiceTranscript(text);
      } catch (reason) {
        setError(readError(reason));
      } finally {
        setVoiceBusy(false);
      }
    })();
  };

  const playMessageVoice = async (messageId: string, content: string) => {
    if (!liveReady) return;
    if (playingMessageId === messageId) return;
    const plain = messageToPlainText(content);
    if (!plain) return;
    playingAudioRef.current?.pause();
    playingAudioRef.current = null;
    setPlayingMessageId(messageId);
    try {
      const tts = await ttsPlaybackViaProxy(plain);
      if (tts.error || !tts.audioBase64) throw new Error(tts.error || "TTS 无音频");
      if (tts.truncated) {
        setError(`朗读已截断至 ${tts.maxChars ?? 300} 字（purpose=playback）`);
      }
      const audio = playAudioBase64(tts.audioBase64, tts.audioContentType || "audio/mpeg");
      playingAudioRef.current = audio;
      audio.onended = () => {
        if (playingAudioRef.current === audio) {
          playingAudioRef.current = null;
          setPlayingMessageId(null);
        }
      };
      audio.onerror = () => {
        setPlayingMessageId(null);
        setError("音频播放失败");
      };
    } catch (reason) {
      setPlayingMessageId(null);
      setError(readError(reason));
    }
  };
  const composerKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    // Don't send while an IME (e.g. 中文输入法) is composing a selection.
    if (event.nativeEvent.isComposing) return;
    if (mentionSuggestions.length > 0) {
      if (event.key === "ArrowDown") { event.preventDefault(); setMentionIndex((i) => (i + 1) % mentionSuggestions.length); return; }
      if (event.key === "ArrowUp") { event.preventDefault(); setMentionIndex((i) => (i - 1 + mentionSuggestions.length) % mentionSuggestions.length); return; }
      if (event.key === "Tab" || event.key === "Enter") { event.preventDefault(); selectMention(mentionSuggestions[Math.min(mentionIndex, mentionSuggestions.length - 1)]); return; }
      if (event.key === "Escape") { event.preventDefault(); setComposer((value) => value.replace(/@([^\s@]*)$/u, "")); return; }
    }
    if (shouldSendOnKey(sendKeyMode, event.key, event.shiftKey, event.ctrlKey, event.metaKey)) {
      event.preventDefault();
      setSlashOpen(false);
      void send();
    }
  };
  const selectMention = (member: Member) => { setComposer((value) => value.replace(/@([^\s@]*)$/u, `@${member.displayName} `)); setSlashOpen(false); };
  const insertAt = () => {
    composerRef.current?.focus();
    setComposer((value) => value + (/\S$/.test(value) ? " @" : "@"));
    requestAnimationFrame(() => {
      const ta = composerRef.current;
      if (ta) ta.setSelectionRange(ta.value.length, ta.value.length);
    });
  };
  const selectSlash = (cmd: string) => {
    setComposer(cmd + (cmd === "/wave" ? " " : ""));
    setSlashOpen(false);
    composerRef.current?.focus();
  };

  const toggleExtension = async (extId: string, enabled: boolean) => {
    if (!current) return;
    setExtTogglingId(extId);
    try {
      const status = await api.setExtensionEnabled(current.group.id, extId, enabled);
      setExtensions((prev) => {
        const others = prev.filter((e) => e.id !== status.id);
        return [...others, status];
      });
      const active = parseExtMainView(mainView);
      if (!enabled && active?.extId === extId) setMainView("chat");
    } catch (reason) {
      setError(readError(reason));
    } finally {
      setExtTogglingId(null);
    }
  };

  const liveExt = extensions.find((e) => e.id === "panellive") ?? null;
  const liveReady = !archived && Boolean(liveExt?.enabled && liveExt.healthy);
  const groupKind = current?.group.groupKind === "chat" ? "chat" : "project";
  const extTabViews = collectExtensionTabViews(extensions, groupKind);
  const extendTabs: UiContribution[] = extTabViews.map((view) => ({
    id: view.viewKey,
    title: view.tab.title,
    slot: "right-tab",
    origin: "extend",
    dockable: true,
    order: 80,
  }));
  const rightTabs = listContributions(extendTabs, "right-tab")
    .map(tab => archived && tab.id === "core.queue" ? { ...tab, title: "历史" } : tab);
  const dockedView = extTabViews.find((view) => view.viewKey === dock.dockedId) ?? null;
  const extPaneView = extTabViews.find((view) => view.viewKey === rightPanelTab && view.viewKey !== dock.dockedId) ?? null;
  const persistDock = (next: DockGeom) => {
    setDock(next);
    writeDockGeom(next);
  };
  const renderExtPane = (view: (typeof extTabViews)[number]) => (
    <ExtensionPanel
      extension={view.ext}
      tab={view.tab}
      group={current?.group ?? null}
      members={members}
      messages={allMessages}
      senderMemberId={senderMemberId}
      onOpenSettings={() => setRightPanelTab("core.settings")}
      onError={(msg) => setError(msg)}
    />
  );

  const addMember = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!isAdmin || archived || !current || current.group.id !== currentGroupIdRef.current) return;
    const attempt = selectionVersion.current;
    if (newMember.kind === "user" && !canSubmitUserMember(newMember.userAddMode, {
      loginUsername: newMember.loginUsername,
      loginPassword: newMember.loginPassword,
      existingAuthUserId: newMember.existingAuthUserId,
    })) {
      setError(
        newMember.userAddMode === "link"
          ? "请选择要加入的已有登录用户"
          : newMember.userAddMode === "invite"
            ? "请填写显示名称"
            : "请填写登录用户名和密码",
      );
      return;
    }
    try {
      const created = await api.addMember({
        groupId: current.group.id,
        kind: newMember.kind,
        displayName: newMember.displayName,
        roleDescription: newMember.roleDescription,
        ...(newMember.kind === "agent" ? buildAgentAdapterPayload({
          adapter: newMember.adapter,
          executablePath: newMember.executablePath,
          model: newMember.model || defaultModelForAdapter(newMember.adapter) || undefined,
          connecterBaseUrl: newMember.connecterBaseUrl,
          connecterEnv: newMember.connecterEnv,
          connecterGroupRef: newMember.connecterGroupRef,
          connecterTargetSubjectId: newMember.connecterTargetSubjectId,
          connecterBearer: newMember.connecterBearer,
        }) : {}),
        ...(newMember.kind === "chatbot" ? {
          chatbotProvider: newMember.chatbotProvider,
          apiKey: newMember.apiKey,
          apiUrl: newMember.apiUrl.trim() || undefined,
          model: newMember.model || defaultModelForAdapter(
            chatbotAdapterFor(newMember.chatbotProvider),
          ) || undefined,
        } : {}),
        loginUsername: newMember.kind === "user" && newMember.userAddMode === "create"
          ? newMember.loginUsername.trim()
          : undefined,
        loginPassword: newMember.kind === "user" && newMember.userAddMode === "create"
          ? newMember.loginPassword
          : undefined,
        existingAuthUserId: newMember.kind === "user" && newMember.userAddMode === "link"
          ? newMember.existingAuthUserId.trim()
          : undefined,
        invite: newMember.kind === "user" && newMember.userAddMode === "invite" ? true : undefined,
      });
      if (attempt === selectionVersion.current && created.inviteUrl && created.inviteToken && currentGroupIdRef.current === current.group.id) {
        setInvitation({ groupId: current.group.id, created });
      }
      setNewMember(emptyMember); setShowAddMember(false); setJoinableUsers([]); await refresh();
    } catch (reason) { setError(readError(reason)); }
  };
  const canInvite = Boolean(!archived && requiresAuth && isAdmin && current && !current.group.isSystem);
  const revokeInvite = async (member: Member) => {
    if (!canInvite || !member.invitePending || member.groupId !== currentGroupIdRef.current) return;
    if (!confirm(`撤销 ${member.displayName} 的邀请？链接和邀请码都将失效。`)) return;
    try {
      await api.revokeInvite(member.groupId, member.id);
    } finally {
      await refresh(member.groupId);
    }
  };
  const leaveControl = requiresAuth && current && (
    <LeaveGroup key={current.group.id} group={current.group} members={members} viewerId={authUser?.userId}
      client={webAccounts} isAdmin={isAdmin} reset={resetWorkspace} />
  );
  const emptyHome = !current && groupsLoaded && groups.length === 0
    ? <EmptyHome canCreate={isAdmin} onCreate={() => setShowCreate(true)} onSettings={() => setMainView("settings")} /> : null;
  const invitationControl = archived && current ? (
    <ArchivedAccess key={current.group.id} group={current.group} members={members} isAdmin={isAdmin}
      web={requiresAuth} viewerId={requiresAuth ? authUser?.userId ?? "" : "seed-user-root"} refresh={refresh} />
  ) : canInvite && current && (
    <>
      <UiButton className="invitation-open" onClick={() => setInvitation({ groupId: current.group.id })}>
        管理邀请
      </UiButton>
      {invitation?.groupId === current.group.id && (
        <InvitationManager key={current.group.id} info={invitation} close={() => setInvitation(null)}
          members={members} refresh={refresh} revoke={revokeInvite} />
      )}
    </>
  );
  const removeMember = async (member: Member, purge?: boolean) => {
    if (!isAdmin || archived || member.groupId !== currentGroupIdRef.current) return;
    if (!current || protectedAdmin(current.group, member)) return;
    if (member.kind !== "user") {
      let request = selectionVersion.current;
      const isCurrent = () => request === selectionVersion.current && currentGroupIdRef.current === member.groupId;
      try {
        const removed = await submitRemoval(current.group, member, purge ?? !member.isActive, question => window.confirm(question));
        if (removed && isCurrent()) {
          request = ++selectionVersion.current;
          await refresh(member.groupId);
        }
      } catch (reason) {
        if (!isCurrent()) return;
        const message = readError(reason);
        if (previewDesign) return message;
        setError(message);
      }
      return;
    }
    const action = memberRosterAction(member);
    if (action === "revoke") {
      try { await revokeInvite(member); } catch (reason) { setError(readError(reason)); }
      return;
    }
    if (action === "delete") {
      if (!confirm(`永久删除 ${member.displayName}？此操作不可恢复（历史消息仍保留）。`)) return;
      try {
        await api.purgeMember(current.group.id, member.id);
        await refresh();
      } catch (reason) { setError(readError(reason)); }
      return;
    }
    if (!confirm(`移除 ${member.displayName}？成员将变为灰色，可再永久删除。`)) return;
    try { await api.removeMember(current.group.id, member.id); await refresh(); } catch (reason) { setError(readError(reason)); }
  };
  const setAdmin = async (memberId: string | null) => {
    if (!isAdmin || !current || archived) return;
    const { group } = current;
    const request = selectionVersion.current;
    const isCurrent = () => request === selectionVersion.current && currentGroupIdRef.current === group.id;
    try {
      const state = await submitAdmin({ group, members, memberId, isCurrent, confirm: question => window.confirm(question) });
      if (!state || !isCurrent()) return;
      ++selectionVersion.current;
      setCurrent(prev => prev?.group.id === group.id && !prev.group.archived
        ? { ...state, messages: mergeHotWithOlder(prev.messages, state.messages) } : prev);
      setGroups(prev => prev.map(g => g.id === group.id ? { ...g, adminMemberId: memberId } : g));
    } catch (reason) {
      if (!isCurrent()) return;
      const message = readError(reason);
      if (previewDesign) return message;
      setError(message);
    }
  };
  const detect = async (member: Member) => {
    if (!isAdmin || archived || !availableMember(member) || member.groupId !== currentGroupIdRef.current) return;
    if (detecting) return;
    setDetecting(member.id);
    try { await api.detectAgent(member.id); await refresh(); } catch (reason) { setError(readError(reason)); }
    finally { setDetecting(null); }
  };
  const managesQueue = current && !archived ? mayManageQueue(current.group.ownerMemberId, senderMemberId, isAdmin) : false;
  const queueAction = async (input: QueueCommand) => {
    if (archived || !current || currentGroupIdRef.current !== current.group.id) throw new Error("群已切换，未执行操作。");
    if (input.action === "stop") {
      const task = current.queue?.running;
      if (!task || input.runId !== task.runId || !canDecide(task, senderMemberId, managesQueue)) return;
      await api.cancelRun(task.runId);
    } else {
      await api.queueAction({ groupId: current.group.id, ...input });
    }
    await refresh(current.group.id);
  };
  const hasGitActivity = !isChatGroup && !current?.group.isSystem && current?.queue?.gitActivity;
  const queuePanel = !archived && current?.queue && (current.queue.running || current.queue.pending.length || current.queue.waiting.length || hasGitActivity || activeRequests(current).length) ? (
    <QueueBar key={current.group.id} state={{ ...current, messages: allMessages }} queue={current.queue} members={members} manager={managesQueue}
      viewerId={senderMemberId} onAction={queueAction} />
  ) : null;
  const canChangeRun = (run: TaskRun) => Boolean(!archived && current && runRoute(current, run, senderMemberId, managesQueue));
  const changeRun = async (run: TaskRun, operation: "cancel" | "retry") => {
    if (archived || !current || currentGroupIdRef.current !== current.group.id) return;
    const route = runRoute(current, run, senderMemberId, managesQueue);
    if (!route) return;
    try {
      if (route === "queue") return await queueAction({ action: operation, runId: run.id });
      if (operation === "cancel") await api.cancelRun(run.id);
      else await api.retryRun(run.id);
      await refresh(current.group.id);
    } catch (reason) { setError(readError(reason)); }
  };
  const changeRunReview = async (run: TaskRun, decision: "approved" | "rejected") => {
    if (!current || currentGroupIdRef.current !== current.group.id || !canChangeRun(run)) return;
    try { await api.setRunReview(run.id, decision); await refresh(current.group.id); } catch (reason) { setError(readError(reason)); }
  };
  const saveSettings = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault(); if (!isAdmin || !settings) return;
    try { setSettings(await api.updateSettings(settings)); } catch (reason) { setError(readError(reason)); }
  };


  const toggleMembers = () => {
    setShowMembers((open) => !open);
  };

  const openRun = (run: TaskRun) => {
    setSelectedRunId(run.id);
    setSelectedMemberId(null);
    setShowMembers(true);
    setRightPanelTab("core.details");
  };
  const selectedRun = current?.runs.find((run) => run.id === selectedRunId) ?? null;
  const selectedMember = members.find((member) => member.id === selectedMemberId) ?? null;
  const goalLabel = !current ? null : projectGoals(current.group) ? "目标" : goals.items.length ? "历史目标" : null;
  const goalPage = current && goalLabel ? (
    <GoalWorkspace key={current.group.id} group={current.group} members={members} canManage={managesQueue} feed={goals} />
  ) : null;
  const knowledgePage = current && !isChatGroup && !current.group.isSystem ? (
    <ExperiencePanel groupId={current.group.id} members={members} project={{
      adminId: current.group.adminMemberId,
      senderId: current.group.archived ? null : versionMemberId,
      onSend: async (text, recipient) => {
        const selection = selectionVersion.current;
        await sendRequest(text, [recipient], true);
        if (selection === selectionVersion.current) setMainView(view => view === "knowledge" ? "chat" : view);
      },
    }} />
  ) : null;
  const pendingGoalChange = !!current && projectGoals(current.group) && goals.items.some(pendingChange);
  const goalStrip = <GoalStrip goals={goals.items} onOpen={() => setMainView("goals")} />;
  const groupNavItems: GroupNavItem[] = [
    { id: "chat", label: "协作" },
    ...(!isChatGroup ? [{ id: "versions", label: "交付" } as GroupNavItem] : []),
    ...(knowledgePage ? [{ id: "knowledge", label: "项目知识" }] : []),
    ...(goalLabel ? [{ id: "goals", label: goalLabel } as GroupNavItem] : []),
    { id: "scene", label: "场景" },
    ...(!archived ? [{ id: "extensions", label: "扩展" } as GroupNavItem] : []),
  ];
  const activeGroupNav =
    mainView === "knowledge" || mainView === "goals" || mainView === "versions" || mainView === "scene" || mainView === "extensions"
      ? mainView
      : mainView === "chat"
        ? "chat"
        : null;

  const createGroupDialog = showCreate && isAdmin && (
    <Modal title="新建群组" onClose={() => setShowCreate(false)}>
      <CreateGroupForm
        ownerName={desktopUsername ?? authUser?.username ?? "我"}
        canCreateProject={canCreateProject}
        roles={presetRoles}
        onCreated={(state) => {
          setShowCreate(false);
          setError(null);
          setGroups((prev) => sortGroupsForSidebar([...prev, state.group]));
          selectGroup(state.group, state);
        }}
      />
    </Modal>
  );

  if (previewDesign) {
    const workbench = (
      <PreviewWorkbench
        invitationControl={invitationControl}
        leaveControl={leaveControl}
        emptyHome={emptyHome}
        accountName={requiresAuth ? authUser?.username : desktopUsername || undefined}
        groups={groups}
        archived={archivedGroups}
        onArchive={archiveApplied}
        current={current && { ...current, messages: allMessages }}
        onlineUserIds={onlineUserIds}
        connected={wsLink.state === "connected"}
        view={mainView}
        goalBar={goalBar}
        goalLabel={goalLabel}
        knowledgePage={knowledgePage}
        goalPage={goalPage}
        goalStrip={goalStrip}
        pendingGoalChange={pendingGoalChange}
        senderMemberId={senderMemberId}
        onRemove={removeMember}
        adminBusy={adminBusy}
        configuring={configuring}
        onSetCliLimits={setCliLimits}
        onSetPanelTools={setPanelTools}
        onSetEffort={setEffort}
        onSwitchCli={switchCli}
        onAdmin={setAdmin}
        isAdmin={isAdmin}
        onSelectGroup={selectGroup}
        onCreateGroup={() => setShowCreate(true)}
        onView={(next) => setMainView(next)}
        queuePanel={queuePanel}
        versionNotice={versionNotice}
        versionMemberId={versionMemberId}
        canChangeRun={canChangeRun}
        quote={quote}
        onQuote={setQuote}
        onSend={sendRequest}
        onMember={(member) => {
          setSelectedMemberId(member.id);
          setSelectedRunId(null);
          setShowMembers(true);
          setRightPanelTab("core.details");
        }}
        onReview={(run, decision) => void changeRunReview(run, decision)}
        onCancelRun={(run) => void changeRun(run, "cancel")}
        onOpenSettings={() => setMainView("settings")}
        onRefresh={async () => { if (current) await refresh(current.group.id); }}
      />
    );
    return <GroupDirectory.Provider value={groupDirectory}><MemberProfiles.Provider value={profiles}><VersionScope key={authUser?.userId} runs={current?.runs} bindings={current?.versionBindings} names={goalBar?.versionNames}>
      {workbench}{createGroupDialog}
    </VersionScope></MemberProfiles.Provider></GroupDirectory.Provider>;
  }

  return <GroupDirectory.Provider value={groupDirectory}><MemberProfiles.Provider value={profiles}><VersionScope key={authUser?.userId} runs={current?.runs} bindings={current?.versionBindings} names={goalBar?.versionNames}>
  <main className="app-shell" ref={frame.rootRef} style={{ ...frame.rootStyle, display: "flex", flexDirection: "column" }} data-left={frame.leftMode} data-right={frame.rightOpen ? "open" : "closed"}>
    {showMembers && <div className="members-backdrop" onClick={() => setShowMembers(false)} />}
    <div style={{ flex: 1, minHeight: 0, width: "100%" }}>
    <Shell
      leftOpen={frame.leftMode === "open"}
      onToggleLeft={frame.toggleLeft}
      onOpenSettings={() => setMainView("settings")}
      showAgentConfig={isAdmin}
      onOpenAgentConfig={() => setMainView("agent-config")}
      showObservability
      onOpenObservability={() => setMainView("observability")}
      brand={<BrandMark />}
      groups={<>
      <div className="sidebar-heading"><span>工作区 · 群</span>{isAdmin && <button className="icon-button" onClick={() => setShowCreate(true)} aria-label="新建群聊">＋</button>}</div>
      <nav className="group-list">
        {activeGroups.map((group) => (
          <div key={group.id} className={`group-item-row ${group.id === current?.group.id ? "selected" : ""} ${(group.unreadCount ?? 0) > 0 ? "has-unread" : ""}`}>
            <button type="button" className="group-item" data-group-id={group.id} onClick={() => selectGroup(group)}>
              <span className="group-avatar"><GroupAvatar group={group} /></span>
              <span className="group-name">{group.name}{group.groupKind === "chat" ? " · 聊" : ""}</span>
              {(group.unreadCount ?? 0) > 0 && (
                <em className="unread-badge" aria-label={`${group.unreadCount} 条未读`}>{formatUnreadBadge(group.unreadCount ?? 0)}</em>
              )}
            </button>
            <ArchiveControl group={group} onArchive={archiveApplied} />
          </div>
        ))}
        {archivedGroups.length > 0 && (
          <div className="archived-section">
            <button type="button" className="archived-toggle" aria-label="已归档" aria-expanded={showArchived} onClick={() => setShowArchived((v) => !v)}>
              {showArchived ? "▾" : "▸"} 已归档（{archivedGroups.length}）
            </button>
            {showArchived && archivedGroups.map((group) => (
              <div key={group.id} className={`group-item-row archived ${group.id === current?.group.id ? "selected" : ""}`}>
                <button type="button" className="group-item" data-group-id={group.id} onClick={() => selectGroup(group)}>
                  <span className="group-avatar"><GroupAvatar group={group} /></span>
                  <span className="group-name">{group.name}</span>
                </button>
                <ArchiveControl group={group} onArchive={archiveApplied} />
              </div>
            ))}
          </div>
        )}
      </nav>
      </>}
      footer={
      <div className="sidebar-footer">
        <button
          type="button"
          className="rail-toggle"
          title={frame.leftMode === "open" ? "折叠为控制轨（56px）· Ctrl/⌘ + 1" : "展开侧栏 · Ctrl/⌘ + 1"}
          aria-label="折叠或展开侧栏"
          onClick={() => frame.toggleLeft()}
        >
          {frame.leftMode === "open" ? "◀◀" : "▶▶"}
        </button>
        <button type="button" className="sidebar-link" onClick={() => setMainView("settings")}>设置</button>
        <button type="button" className="sidebar-link" onClick={() => setMainView("observability")}>可观测</button>
        {isAdmin && <button type="button" className="sidebar-link" onClick={() => setMainView("agent-config")}>Agent 配置</button>}
        {requiresAuth && <button onClick={() => goLogin(null)}>退出登录{authUser ? `（${authUser.username}）` : ""}</button>}
      </div>
      }
      header={current ? <>
          <button className="icon-button mobile-nav" onClick={frame.toggleLeft} aria-label="群列表">☰</button>
          <span className="group-profile-icon"><GroupAvatar group={current.group} /></span>
          <div className="chat-title">
            <h1>
              {current.group.name}
              <span className="chip">{isChatGroup ? "chat" : "project"}</span>
            </h1>
            <p>
              {rosterHint ? `${rosterHint} · ` : ""}
              {activeMembers.length} 名成员
            </p>
          </div>
          <div className="header-right">
            {liveReady && <span className="status-chip">Live</span>}
            <button
              type="button"
              className={`icon-btn ${mainView === "scene" ? "on" : ""}`}
              onClick={() => setMainView(mainView === "scene" ? "chat" : "scene")}
              aria-label="像素场景"
              aria-pressed={mainView === "scene"}
              title="像素场景（实验）：把成员放进取景框"
            >
              ◧
            </button>
            <button
              type="button"
              className={`icon-btn ${showMembers ? "on" : ""}`}
              onClick={toggleMembers}
              aria-label="成员 / Agent 面板"
              aria-pressed={showMembers}
              title="成员 / Agent 面板（Ctrl/⌘ + 2）"
            >
              ☰
            </button>
            <RuntimeHeaderThemePop open={false} onPick={() => undefined} />
          </div>
      </> : null}
      nav={current ? (
        <>
          <GroupNavigation items={groupNavItems} active={activeGroupNav} onSelect={(id) => setMainView(id)} />
          {mainView !== "chat" && current.queue?.running?.warningId && queuePanel}
        </>
      ) : null}
      wave={isGuideGroup && mainView === "chat" ? (
        <GuideNextStep onCreate={() => setShowCreate(true)} />
      ) : !isChatGroup && current && mainView === "chat" ? (
        <>
        {pendingGoalChange && goalStrip}
        <div className={`wp-summary${summaryOpen ? "" : " is-collapsed"}`}>
          <button
            type="button"
            className="wp-summary-toggle"
            aria-expanded={summaryOpen}
            aria-label={summaryOpen ? "收起项目摘要" : "展开项目摘要"}
            onClick={toggleSummary}
          >
            {summaryOpen ? "⌃" : "⌄"}
          </button>
          {summaryOpen && (
          <>
          <div
            className="goal-bar"
            data-status={goalBar?.status ?? "idle"}
            onClick={() => setMainView("versions")}
            role="button"
            tabIndex={0}
            onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); setMainView("versions"); } }}
            title="查看版本 / Wave"
          >
            <span className="g-flag">{goalBar?.versionName ?? "WAVE"}</span>
            <span className="g-wave">{goalBar?.waveTitle ?? "尚未建立 Wave · 点此到版本页"}</span>
            <span className="progress"><i style={{ width: `${goalBar && goalBar.total ? Math.round((goalBar.done / goalBar.total) * 100) : 0}%` }} /></span>
            <span className="g-act">{goalBar ? `${goalBar.done}/${goalBar.total} 完成` : "0/0"}</span>
          </div>
          {!pendingGoalChange && goalStrip}
          </>
          )}
        </div>
        </>
      ) : null}
      chat={mainView === "settings" && (current || emptyHome) ? (
        <SettingsPage
          isAdmin={isAdmin}
          sendKeyMode={sendKeyMode}
          onSendKeyModeChange={(mode) => { setSendKeyMode(mode); saveSendKeyMode(mode); }}
          onError={(msg) => setError(msg)}
        />
      ) : current ? (
        mainView === "extensions" ? (
          <ExtensionsPage
            group={current.group}
            members={members}
            messages={allMessages}
            senderMemberId={senderMemberId}
            views={extTabViews}
            onOpenSettings={() => setRightPanelTab("core.settings")}
            onError={(msg) => setError(msg)}
          />
        ) : mainView === "observability" ? (
          <ObservabilityPage
            groupId={current?.group.id ?? null}
            members={members}
            ownerId={current?.group.ownerMemberId ?? null}
            isAdmin={isAdmin}
            onError={setError}
          />
        ) : mainView === "scene" ? (
          <SceneSlot
            groupId={current.group.id}
            members={members}
            runs={current.runs}
            onExit={() => setMainView("chat")}
            onSelectAgent={() => setShowMembers(true)}
          />
        ) : mainView === "knowledge" ? (
          knowledgePage
        ) : mainView === "goals" ? (
          goalPage
        ) : !isChatGroup && mainView === "versions" ? (
          <DeliveryPage key={"versions-" + current.group.id}
            isAdmin={isAdmin}
            group={current.group}
            members={members}
            senderMemberId={versionMemberId}
            onError={setError}
            onGotoChat={() => setMainView("chat")}
          />
        ) : isAdmin && mainView === "dsh" ? (
            <DSHView onClose={() => setMainView("chat")} />
        ) : isAdmin && mainView === "agent-config" ? (
          <AgentConfigView
            onError={(msg) => setError(msg)}
            onStatusChange={setAgentCfgImported}
          />
        ) : <>
        {queuePanel}
        <div className="message-list-shell">
        <div className="message-list" ref={messageListRef} onScroll={handleMessageScroll}>
          {!archived && current.messages.length === 0 && <div className="empty-chat"><strong>{current.group.name}</strong><span>{isChatGroup ? "添加聊天机器人后，输入 @名称 开始对话。" : "添加 Agent 后，在消息中输入 @名称 开始协作。"}</span><span className="empty-chat-sub">{sendKeyHint(sendKeyMode)} · @ 触发成员菜单</span></div>}
          {(hasMoreOlder || visibleCount < allMessages.length || loadingOlder) && (
            <div className="day-divider history-load-hint">
              <span>
                {loadingOlder
                  ? "加载更早消息…"
                  : `上滑加载更早 · 显示 ${visibleMessages.length}/${totalHint}`}
              </span>
            </div>
          )}
          {visibleMessages.length > 0 && (
            <ChatTranscript
              reworks={current.reworks}
              appendHistory={current.queue?.appendHistory}
              cardScope={current}
              messages={visibleMessages}
              members={members}
              runs={current.runs}
              viewerMemberId={senderMemberId}
              canChangeRun={canChangeRun}
              onRun={changeRun}
              voiceUxEnabled={liveReady}
              playingMessageId={playingMessageId}
              onPlayVoice={playMessageVoice}
              onQuote={archived ? undefined : (reply) => { setQuote(reply); composerRef.current?.focus(); }}
              onOpenRun={openRun}
              onReview={(run, decision) => void changeRunReview(run, decision)}
            />
          )}
          {current.runs
            .filter((run) => (run.status === "queued" || run.status === "running") && (!run.outputMessageId || !current.messages.some((message) => message.id === run.outputMessageId)))
            .map((run) => {
              const agent = members.find((member) => member.id === run.agentMemberId);
              return (
                <div key={`pending-${run.id}`} className="message-row is-responding">
                  <Avatar member={agent} responding />
                  <div className="message-content">
                    <div className="message-meta"><strong>{agent?.displayName ?? "Agent"}</strong><Status status={run.status} />{run.phase && <em className="phase-badge">{PHASE_LABEL[run.phase] ?? run.phase}</em>}</div>
                    <div className="bubble streaming"><TypingIndicator label={run.phase ? (PHASE_LABEL[run.phase] ?? run.phase) : run.status === "queued" ? "排队中" : "…"} /></div>
                  </div>
                </div>
              );
            })}
        </div>
        {showJumpBottom && (
          <button
            type="button"
            className="jump-bottom-btn"
            onClick={() => scrollMessagesToBottom(true)}
            title="回到最下方"
          >
            ↓ {newSinceScroll > 0 ? `${newSinceScroll} 条新消息` : "最新"}
          </button>
        )}
        </div>
        </>
      ) : groups.length === 0 && groupsLoaded ? (
        emptyHome
      ) : <div className="loading">正在打开本地群聊…</div>}
      composer={archived && mainView === "chat" ? <ArchivedNotice /> : current && mainView !== "dsh" && mainView !== "agent-config" && mainView !== "scene" && mainView !== "knowledge" && mainView !== "goals" && mainView !== "observability" && mainView !== "settings" && mainView !== "extensions" && !(!isChatGroup && mainView === "versions") ? <div className="wp-composer-anchor">
          {slashOpen && (
            <div className="mention-menu slash-menu">
              {SLASH_COMMANDS.map((c) => (
                <button key={c.cmd} type="button" onClick={() => selectSlash(c.cmd)}>
                  <code>{c.cmd}</code>
                  <small>{c.hint}</small>
                </button>
              ))}
            </div>
          )}
          {mentionSuggestions.length > 0 && (
            <div className="mention-menu">
              {mentionSuggestions.map((member, index) => (
                <button key={member.id} className={index === mentionIndex ? "mention-active" : ""} onMouseEnter={() => setMentionIndex(index)} onClick={() => selectMention(member)}>
                  <Avatar member={member} />
                  <span>{member.displayName}<small>{member.kind === "agent" ? member.roleDescription || member.adapter : member.kind === "chatbot" ? "聊天机器人" : "用户"}</small></span>
                </button>
              ))}
            </div>
          )}
          {versionNotice(composer, () => setComposer(value => value === composer ? "" : value))}
          <Composer
            quote={quote}
            onClearQuote={() => setQuote(null)}
            tools={<>
              <button type="button" className="tool-btn" title="提及成员（输入 @ 亦可）" onClick={insertAt}>@</button>
              <CollaborationHelp />
              {isAdmin && <button type="button" className="tool-btn" disabled={ocrRunning || ocrPasting} title={ocrPasting ? "正在识别粘贴的图片…" : "从图片识别文字"} onClick={() => void handleOcr()}>{ocrPasting ? "…" : "🖼"}</button>}
              {liveReady && (
                <button
                  type="button"
                  className={`tool-btn${voiceHolding ? " on" : ""}`}
                  disabled={voiceBusy || sending}
                  title={secureMicAvailable() ? "按住说话，松手发送" : "需要 HTTPS 或 localhost 才能使用麦克风"}
                  onPointerDown={onHoldTalkStart}
                  onPointerUp={onHoldTalkEnd}
                  onPointerCancel={onHoldTalkEnd}
                  onContextMenu={(e) => e.preventDefault()}
                >
                  {voiceBusy ? "…" : "🎙"}
                </button>
              )}
              <button
                type="button"
                className="tool-btn spacer"
                title="斜杠命令 /board /approve /wave"
                onClick={() => {
                  setComposer((v) => (v.startsWith("/") ? v : v ? v : "/"));
                  setSlashOpen(true);
                  composerRef.current?.focus();
                }}
              >
                /
              </button>
            </>}
            textarea={<textarea ref={composerRef} rows={2} value={composer} onChange={(event) => { const value = event.target.value; setComposer(value); setSlashOpen(value.startsWith("/") && !value.includes(" ")); }} onKeyDown={composerKeyDown} onPaste={handlePaste} placeholder={`给群里的 Agent 派活…  @ 提及 · ${sendKeyHint(sendKeyMode)} · 草稿自动保存`} />}
            hint={<>
              <span><kbd>@</kbd> 提及</span>
              <span><kbd>/</kbd> 命令</span>
              <button
                type="button"
                className="quiet-button send-key-toggle"
                title="切换发送快捷键"
                onClick={() => {
                  const next: SendKeyMode = sendKeyMode === "enter" ? "ctrlEnter" : "enter";
                  setSendKeyMode(next);
                  saveSendKeyMode(next);
                }}
              >
                <kbd>{sendKeyMode === "enter" ? "Enter" : "Ctrl+Enter"}</kbd> 发送
              </button>
              <button className="send-btn" disabled={!composer.trim() || sending} onClick={() => void send()}>{sending ? "发送中" : "发送 ⏎"}</button>
            </>}
          />
      </div> : null}
      right={current && showMembers ? <RightDockHost
      tabs={rightTabs}
      activeId={rightPanelTab}
      onSelect={(id) => {
        setRightPanelTab(id);
        if (id === "core.details") setDetailInner("home");
      }}
      dockedId={dock.dockedId}
      onDock={(id) => {
        persistDock({ ...dock, dockedId: id });
        setRightPanelTab("core.members");
      }}
      onUndock={() => persistDock({ ...dock, dockedId: null })}
      dockWidth={dock.width}
      onDockWidth={(width) => persistDock({ ...dock, width })}
      dockPane={dockedView ? renderExtPane(dockedView) : null}
      onClose={() => setShowMembers(false)}
      pane={<>
      {rightPanelTab === "core.members" && isGuideGroup ? (
        <div className="details-pane">
          <strong>引导群成员</strong>
          {activeMembers.map(member => <p key={member.id}>{member.displayName}</p>)}
        </div>
      ) : rightPanelTab === "core.members" ? <>
        {leaveControl}
        {(current.group.announcement ?? "").trim() && (
          <div className="announce-banner" title={current.group.announcement}>
            公告：{(current.group.announcement ?? "").slice(0, 120)}{(current.group.announcement ?? "").length > 120 ? "…" : ""}
          </div>
        )}
        <Roster
          canManageMembers={isAdmin && !archived}
          canInvite={canInvite}
          canChangeRun={canChangeRun}
          members={members}
          group={current.group}
          runs={current.runs}
          detectingId={detecting}
          onlineUserIds={onlineUserIds}
          askMode={adminInAsk}
          adminBusy={adminBusy}
          configuring={configuring}
          onAdmin={setAdmin}
          onRemove={removeMember}
          onDetect={detect}
          onModel={(m, model) => void changeMemberModel(m, model)}
          onEditApiKey={requiresAuth ? undefined : changeMemberApiKey}
          onEditApiUrl={requiresAuth ? undefined : changeMemberApiUrl}
          onOpenDetail={(member) => {
            setSelectedMemberId(member.id);
            setSelectedRunId(null);
            setShowMembers(true);
            setRightPanelTab("core.details");
          }}
          onCancelRun={(run) => void changeRun(run, "cancel")}
          onOpenDsh={() => setMainView("dsh")}
        />
        {invitationControl}
        {isAdmin && !archived && showAddMember ? <form className="add-member-form" onSubmit={addMember}>
          <p className="member-form-legend">成员类型</p>
          <select
            value={addMemberKind}
            onChange={(event) => {
              const kind = event.target.value as NewMember["kind"];
              if (kind === "chatbot" && chatbotTaken) return;
              setNewMember((value) => ({ ...value, kind }));
            }}
          >
            <option value="agent">Agent</option>
            <option value="user">用户</option>
            <option value="chatbot" disabled={chatbotTaken}>
              {chatbotTaken ? "聊天机器人（项目群已有）" : "聊天机器人"}
            </option>
          </select>
          {chatbotTaken && (
            <p className="form-hint">项目群限 1 个聊天机器人；聊天群可添加多个。</p>
          )}
          <label className="member-field"><span>显示名称</span>
            <input autoFocus value={newMember.displayName} onChange={(event) => setNewMember((value) => ({ ...value, displayName: event.target.value }))} placeholder="成员显示名称" required />
          </label>
          <label className="member-field"><span>角色说明</span>
            <input value={newMember.roleDescription} onChange={(event) => setNewMember((value) => ({ ...value, roleDescription: event.target.value }))} placeholder={addMemberKind === "agent" ? "职责，例如：代码审查" : addMemberKind === "chatbot" ? "机器人说明（可选）" : "成员说明（可选）"} />
          </label>
          {addMemberKind === "user" && <>
            <p className="member-form-legend">账号</p>
            <select
              value={newMember.userAddMode}
              onChange={(event) => setNewMember((value) => ({
                ...value,
                userAddMode: event.target.value as UserAddMode,
                existingAuthUserId: "",
              }))}
            >
              <option value="create">创建新账号</option>
              <option value="link">加入已有账号</option>
              {canInvite && <option value="invite">邀请链接（待接受）</option>}
            </select>
            {newMember.userAddMode === "create" ? <>
              <label className="member-field"><span>登录用户名</span>
                <input value={newMember.loginUsername} onChange={(event) => setNewMember((value) => ({ ...value, loginUsername: event.target.value }))} placeholder="登录用户名" required autoComplete="off" />
              </label>
              <label className="member-field"><span>登录密码</span>
                <input type="password" value={newMember.loginPassword} onChange={(event) => setNewMember((value) => ({ ...value, loginPassword: event.target.value }))} placeholder="登录密码" required autoComplete="new-password" />
              </label>
              <p className="form-hint">对方用该用户名/密码登录后，只能看到并进入本群对话。若用户名已存在，请改选「加入已有账号」。</p>
            </> : newMember.userAddMode === "invite" ? (
              <p className="form-hint">邀请链接和邀请码长期有效，任一方式成功加入后同时失效。管理员可在对方加入前撤销。</p>
            ) : <>
              <select
                value={newMember.existingAuthUserId}
                onChange={(event) => {
                  const id = event.target.value;
                  const picked = joinableUsers.find((u) => u.id === id);
                  setNewMember((value) => ({
                    ...value,
                    existingAuthUserId: id,
                    displayName: value.displayName.trim() || picked?.username || value.displayName,
                  }));
                }}
                required
              >
                <option value="">选择已有登录用户…</option>
                {joinableUsers.map((u) => (
                  <option key={u.id} value={u.id}>{u.username}</option>
                ))}
              </select>
              <p className="form-hint">将已有登录用户拉入本群（无需再设密码）；列表不含已在本群的用户。</p>
            </>}
          </>}
          {addMemberKind === "agent" && <>
            <p className="member-form-legend">Agent 配置</p>
            <label className="member-field"><span>适配器</span>
            <select value={newMember.adapter} onChange={(event) => {
              const adapter = event.target.value;
              setNewMember((value) => ({ ...value, adapter, model: defaultModelForAdapter(adapter) }));
            }}>
            {cliAdapters.map((a) => (
              <option key={a.id} value={a.id}>{a.displayName}</option>
            ))}
            </select>
            </label>
            {!isConnecterRemote && modelsForAdapter(newMember.adapter).length > 0 && (
              <label className="member-field"><span>模型</span>
                <select value={newMember.model || defaultModelForAdapter(newMember.adapter)} onChange={(event) => setNewMember((value) => ({ ...value, model: event.target.value }))}>
                  {modelsForAdapter(newMember.adapter).map((m) => <option key={m} value={m}>{m}</option>)}
                </select>
              </label>
            )}
            {isConnecterRemote ? <>
              <input
                type="url"
                value={newMember.connecterBaseUrl}
                onChange={(event) => setNewMember((value) => ({ ...value, connecterBaseUrl: event.target.value }))}
                placeholder="Connecter Base URL，例如 http://127.0.0.1:9080"
                required
              />
              <input
                value={newMember.connecterEnv}
                onChange={(event) => setNewMember((value) => ({ ...value, connecterEnv: event.target.value }))}
                placeholder="环境（env）"
                required
              />
              <input
                value={newMember.connecterGroupRef}
                onChange={(event) => setNewMember((value) => ({ ...value, connecterGroupRef: event.target.value }))}
                placeholder="Group Ref，例如 wp:ecs-canary:seed-group-ohmyworkpanel"
                required
              />
              <input
                value={newMember.connecterTargetSubjectId}
                onChange={(event) => setNewMember((value) => ({ ...value, connecterTargetSubjectId: event.target.value }))}
                placeholder="远端 Runner Subject ID"
                required
              />
              <input
                type="password"
                autoComplete="new-password"
                value={newMember.connecterBearer}
                onChange={(event) => setNewMember((value) => ({ ...value, connecterBearer: event.target.value }))}
                placeholder="WorkPanel 专用 Connecter Bearer"
                required
              />
              <p className="form-hint">Bearer 独立保存，不会当作普通 Agent API Key 使用或回显。</p>
            </> : (
              <input value={newMember.executablePath} onChange={(event) => setNewMember((value) => ({ ...value, executablePath: event.target.value }))} placeholder="可执行文件路径（可选）" />
            )}
          </>}
          {addMemberKind === "chatbot" && <>
            <p className="member-form-legend">机器人接口</p>
            <label className="member-field"><span>服务商</span>
            <select value={newMember.chatbotProvider} onChange={(event) => {
              const chatbotProvider = event.target.value as NewMember["chatbotProvider"];
              setNewMember((value) => ({ ...value, chatbotProvider, model: defaultModelForAdapter(chatbotAdapterFor(chatbotProvider)) }));
            }}>
              <option value="opencode-go">OpenCode Go</option>
              <option value="deepseek">DeepSeek 官方</option>
              <option value="custom">自定义（OpenAI 兼容）</option>
            </select>
            </label>
            <input
              value={newMember.apiUrl}
              onChange={(event) => setNewMember((value) => ({ ...value, apiUrl: event.target.value }))}
              placeholder="OpenAI 兼容端点，如 https://api.xxx.com/v1（自动拼 /chat/completions；不要填网站首页）"
              required={newMember.chatbotProvider === "custom"}
            />
            <input
              list="chatbot-model-options"
              value={newMember.model || defaultModelForAdapter(chatbotAdapterFor(newMember.chatbotProvider))}
              onChange={(event) => setNewMember((value) => ({ ...value, model: event.target.value }))}
              placeholder="模型名（可直接输入任意模型，或从候选列表选择）"
            />
            <datalist id="chatbot-model-options">
              {modelsForAdapter(chatbotAdapterFor(newMember.chatbotProvider)).map((m) => (
                <option key={m} value={m} />
              ))}
            </datalist>
            <input type="password" autoComplete="off" value={newMember.apiKey} onChange={(event) => setNewMember((value) => ({ ...value, apiKey: event.target.value }))} placeholder="API Key（仅存服务器，不进 git）" required />
            <p className="form-hint">{isChatGroup ? "聊天群可添加多个机器人。" : "项目群仅可添加一个聊天机器人。"}</p>
          </>}
          <div><button type="button" className="quiet-button" onClick={() => setShowAddMember(false)}>取消</button><button type="submit">添加</button></div>
        </form> : isAdmin && !archived ? <button className="add-member-button" onClick={() => { setNewMember(emptyMember); setShowAddMember(true); }}>＋ 邀请成员</button> : null}
      </> : rightPanelTab === "core.queue" ? archived ? <ArchivedRuns state={current} onOpen={openRun} />
      : <RunQueuePane canChangeRun={canChangeRun} runs={current.runs} members={members} onCancel={(run) => void changeRun(run, "cancel")} onReview={(run, decision) => void changeRunReview(run, decision)} />
      : rightPanelTab === "core.details" ? (selectedRun ? (
        <RunDetails
          canChange={canChangeRun(selectedRun)}
          run={selectedRun}
          scope={current}
          onOpenRun={openRun}
          member={members.find((member) => member.id === selectedRun.agentMemberId)}
          parent={current?.runs.find((candidate) => candidate.id === selectedRun.parentRunId) ?? null}
          onClose={() => setSelectedRunId(null)}
          onCancel={(run) => void changeRun(run, "cancel")}
          onRetry={(run) => void changeRun(run, "retry")}
          onReview={(run, decision) => void changeRunReview(run, decision)}
        />
      ) : selectedMember && !isGuideGroup ? (
        <MemberDetail
          key={memberConfigKey(selectedMember)}
          configBusy={configuring.has(selectedMember.id)}
          onSetCliLimits={setCliLimits}
          onSetPanelTools={setPanelTools}
          onSetEffort={setEffort}
          onSwitchCli={switchCli}
          canEditSecrets={!requiresAuth}
          isAdmin={isAdmin}
          canInvite={canInvite}
          member={selectedMember}
          group={current!.group}
          runs={current?.runs ?? []}
          detecting={detecting === selectedMember.id}
          onlineUserIds={onlineUserIds}
          onClose={() => setSelectedMemberId(null)}
          onDetect={(member) => void detect(member)}
          adminBusy={adminBusy}
          onRefresh={() => refresh(current?.group.id)}
          onAdmin={(memberId) => void setAdmin(memberId)}
          onRemove={removeMember}
          onModel={(member, model) => void changeMemberModel(member, model)}
          onApiKey={changeMemberApiKey}
          onError={(message) => setError(message)}
        />
      ) : <div className="details-pane">
        {detailInner !== "home" && (
          <div className="details-links" style={{ paddingBottom: 0 }}>
            <button type="button" onClick={() => setDetailInner("home")}>← 返回详情</button>
          </div>
        )}
        {detailInner === "home" ? (
          <div className="details-links">
            {!isChatGroup && <button type="button" onClick={() => setMainView("versions")}>版本管理<small>Wave / 路线图</small></button>}
            {isAdmin && <button type="button" onClick={() => setDetailInner("experiences")}>经验<small>可复用的群内笔记</small></button>}
            {isAdmin && <button type="button" onClick={() => setDetailInner("logs")}>日志<small>运行与排障</small></button>}
          </div>
        ) : detailInner === "experiences" ? <ExperiencePanel groupId={current.group.id} members={members} />
        : <LogsPanel isAdmin={isAdmin} onError={setError} />}
      </div>
      )
      : rightPanelTab === "core.settings" ? (
        <div className="settings-pane modal-form settings-modal">
          <h3 className="settings-section-title">外观</h3>
          <RuntimeThemeSwitcher />
          {isAdmin && current && (
            <div className="extension-settings">
              <h3 className="settings-section-title">运行 · Extend</h3>
              {extensions.length === 0 ? (
                <p className="form-hint">未发现扩展（检查 OHMYWORKPANEL_EXTENSION_ROOTS / 清单文件）。</p>
              ) : (
                extensions.map((ext) => (
                  <div key={ext.id} className="extension-settings-row">
                    <label className="settings-check">
                      <input
                        type="checkbox"
                        checked={Boolean(ext.enabled)}
                        disabled={extTogglingId === ext.id}
                        onChange={(e) => void toggleExtension(ext.id, e.target.checked)}
                      />
                      {ext.name}
                      <span className="form-hint" style={{ marginLeft: 8 }}>
                        {ext.version} · {ext.healthy ? "health ok" : "health down"}
                        {ext.healthDetail ? ` · ${ext.healthDetail}` : ""}
                      </span>
                    </label>
                  </div>
                ))
              )}
            </div>
          )}
          <div className="extension-settings">
            <h3 className="settings-section-title">进程指标（主进程）</h3>
            <p className="form-hint">
              {metrics
                ? `CPU ${metrics.cpuPct.toFixed(1)}% · RSS ${metrics.rssMib.toFixed(1)} MiB · 采样 ${new Date(metrics.ts).toLocaleTimeString()}`
                : "打开设置后每 5s 拉取 /api/metrics/latest"}
            </p>
          </div>
          {isAdmin && settings ? (
            <form className="modal-form" onSubmit={saveSettings}>
              <NumberSetting label="每群并发任务" value={settings.maxConcurrentRuns} onChange={(value) => setSettings({ ...settings, maxConcurrentRuns: value })} min={1} max={8} />
              <NumberSetting label="任务超时（秒）" value={settings.runTimeoutSeconds} onChange={(value) => setSettings({ ...settings, runTimeoutSeconds: value })} min={30} max={7200} />
              <NumberSetting label="工作群上下文消息数" value={settings.contextMessageLimit} onChange={(value) => setSettings({ ...settings, contextMessageLimit: value })} min={5} max={200} />
              <NumberSetting label="聊天群/机器人上下文" value={settings.chatContextMessageLimit ?? 12} onChange={(value) => setSettings({ ...settings, chatContextMessageLimit: value })} min={5} max={40} />
              <NumberSetting label="管理员最大派生层级" value={settings.maxDelegationDepth} onChange={(value) => setSettings({ ...settings, maxDelegationDepth: value })} min={0} max={4} />
              <h3 className="settings-section-title">心跳</h3>
              <label className="settings-check">
                <input
                  type="checkbox"
                  checked={settings.heartbeatAuto !== false}
                  onChange={(e) => setSettings({ ...settings, heartbeatAuto: e.target.checked })}
                />
                Auto（聚焦/后台动态频率；不做 100ms HTTP 轮询）
              </label>
              <NumberSetting
                label="聚焦心跳（秒）"
                value={settings.heartbeatFocusSeconds ?? 1}
                onChange={(value) => setSettings({ ...settings, heartbeatFocusSeconds: value })}
                min={1}
                max={30}
              />
              <NumberSetting
                label="非聚焦心跳（秒）"
                value={settings.heartbeatBackgroundSeconds ?? 5}
                onChange={(value) => setSettings({ ...settings, heartbeatBackgroundSeconds: value })}
                min={1}
                max={60}
              />
              <p className="form-hint">
                {formatHeartbeatLabel({
                  focused: pageFocused,
                  settings: {
                    heartbeatAuto: settings.heartbeatAuto !== false,
                    heartbeatFocusSeconds: settings.heartbeatFocusSeconds ?? 1,
                    heartbeatBackgroundSeconds: settings.heartbeatBackgroundSeconds ?? 5,
                  },
                  memoryPressure: detectMemoryPressure(
                    typeof navigator !== "undefined"
                      ? (navigator as Navigator & { deviceMemory?: number }).deviceMemory
                      : undefined,
                  ),
                })}
              </p>
              <h3 className="settings-section-title">更新</h3>
              <FormField
                label="更新清单 URL"
                htmlFor="update-manifest-url"
                hint="留空时自动发现本机 Web 服务或云端更新源。"
              >
                <input
                  id="update-manifest-url"
                  value={manifestUrl}
                  onChange={(event) => setManifestUrl(event.target.value)}
                  placeholder="可选：自定义清单 URL"
                />
              </FormField>
              <ButtonGroup align="start">
                <UiButton type="button" size="sm" onClick={() => void runUpdateCheck()} disabled={updating}>
                  {updating ? "检查中…" : "检查更新"}
                </UiButton>
                {updateMsg && <span className="form-hint">{updateMsg}</span>}
              </ButtonGroup>
              <button className="primary-wide" type="submit">保存设置</button>
            </form>
          ) : (
            <p className="form-hint">主题已即时生效。运行参数仅管理员可改。</p>
          )}
          {!isGuideGroup && <>
          <h3 className="settings-section-title">本群</h3>
          <GroupSettingsView
            group={current.group}
            members={members}
            runs={current.runs}
            isAdmin={isAdmin}
            onGroupPatch={(g) => {
              setCurrent((prev) => prev?.group.id === g.id && !prev.group.archived ? { ...prev, group: { ...prev.group, announcement: g.announcement } } : prev);
              setGroups((prev) => prev.map((x) => (x.id === g.id && !x.archived ? { ...x, announcement: g.announcement } : x)));
            }}
            onMemberPatch={(m) => {
              setCurrent((prev) => {
                if (!prev || prev.group.archived || prev.group.id !== m.groupId || prev.group.workspacePath !== current.group.workspacePath) return prev;
                return {
                  ...prev,
                  members: prev.members.map((x) => (x.id === m.id && availableMember(x)
                    ? { ...x, workspacePath: m.workspacePath } : x)),
                };
              });
            }}
            onError={(msg) => setError(msg)}
          />
          </>}
          <details className="help-fold">
            <summary>键盘与斜杠</summary>
            <table>
              <tbody>
                <tr><td><code>Ctrl/⌘ + 1</code></td><td>左栏展开 / 折叠为控制轨</td></tr>
                <tr><td><code>Ctrl/⌘ + 2</code></td><td>打开或关闭右栏</td></tr>
                <tr><td><code>@</code></td><td>提及成员</td></tr>
                <tr><td><code>/</code></td><td>/board /approve /wave</td></tr>
              </tbody>
            </table>
          </details>
        </div>
      ) : extPaneView ? renderExtPane(extPaneView)
      : <p className="form-hint">选择一个页签。</p>}
      </>}
    /> : null}
    />
    </div>

    {createGroupDialog}
    {releasingBannerText(wsLink.state, wsLink.elapsedMs) && (
      <Toast tone="warning" stacked={Boolean(error)}>{releasingBannerText(wsLink.state, wsLink.elapsedMs)}</Toast>
    )}
    {error && <Toast tone="danger" onClose={() => setError(null)}>{error}</Toast>}
    {updateNotice && updateNotice.hasUpdate && updateNotice.latestVersion && (
      <Modal title="发现新版本" onClose={() => setUpdateNotice(null)}>
        <p className="form-hint" style={{ marginBottom: 10 }}>
          {updateNotice.currentVersion} → <strong>{updateNotice.latestVersion}</strong>
          {updateNotice.notes ? `\u3000${updateNotice.notes}` : ""}
        </p>
        <ButtonGroup align="stretch">
          <UiButton
            type="button"
            variant="primary"
            disabled={updatingNow}
            onClick={() => void startUpdate(updateNotice)}
          >
            {updatingNow ? "更新中…" : "立即更新"}
          </UiButton>
          <UiButton
            type="button"
            size="sm"
            onClick={() => {
              if (updateNotice.latestVersion) localStorage.setItem("updateIgnored", updateNotice.latestVersion);
              setUpdateNotice(null);
            }}
          >
            忽略此版本
          </UiButton>
          <UiButton type="button" size="sm" onClick={() => setUpdateNotice(null)}>稍后</UiButton>
        </ButtonGroup>
      </Modal>
    )}
  </main>
  </VersionScope></MemberProfiles.Provider></GroupDirectory.Provider>;
}

function DSHView({ onClose }: { onClose?: () => void }) {
  return (
    <div className="live-panel dsh-view">
      <div className="dsh-view-head">
        <p className="live-panel-hint">
          已嵌入 DeepSeek Harness Web 界面（{DSH_WEB_URL}）。
          若未启动，请在服务器上运行 <code>dsh web</code>（默认 :3080）；面板直接嵌入本机该端口。
        </p>
        {onClose && (
          <button type="button" className="pm-btn sm" onClick={onClose}>
            返回聊天
          </button>
        )}
      </div>
      <iframe
        title="DeepSeek Harness Web"
        className="live-frame"
        src={DSH_WEB_URL}
        allow="microphone; autoplay"
      />
    </div>
  );
}


function NumberSetting({ label, value, onChange, min, max }: { label: string; value: number; onChange: (value: number) => void; min: number; max: number }) { return <label>{label}<input type="number" min={min} max={max} value={value} onChange={(event) => onChange(Number(event.target.value))} /></label>; }
