//! 参考站 ohmyworkpanel-design-1105 的 1:1 前台实现（第一阶段：主壳 + 协作）。
//!
//! 类名/结构/尺寸严格对齐参考站；数据来自真实 group state。
//! 入口：`?design=1105` 或 localStorage `omwp.design=1105`。

import { useContext, useEffect, useMemo, useRef, useState } from "react";

import { ProfileAvatar, ProfileName } from "../accounts/MemberProfile";
import { createPortal } from "react-dom";
import { Modal } from "../components/ui";
import { versionSendError } from "../workflow/versionOwnership";
import { ArchivedRuns } from "../groups/ArchivedRuns";
import { GroupWorkspace } from "../groups/GroupWorkspace";
import { GroupRulesView } from "../groups/GroupRulesView";
import { ArchiveControl, ArchivedNotice } from "../groups/ArchiveControl";
import { GroupAvatar, GroupProfileSettings } from "../groups/GroupProfileSettings";
import { sendKeyHint, shouldSendOnKey, type SendKeyMode } from "../chat/sendKey";
import { Divider, type useAppFrame } from "../components/ui";
import { useTheme } from "../theme";
import { AgentsPage, DeliveryPage, LogsPage, ScenePage, SettingsPage } from "./PreviewPages";

import { DesktopGuide } from "../accounts/desktopSetup";
import { GuideNextStep } from "../accounts/GuideNextStep";
import { LazyChannelPart, MarkdownBlock } from "../components/furniture";
import { PHASE_LABEL } from "../components/uiShared";
import { AppendedInstructions } from "../chat/RunControls";
import { canRemoveWorker } from "../members/retirement";
import { unsupportedWorker, availableMember, dispatchableMember, blockedRuntime } from "../members/memberForm";
import { WorkerRemoval, type RemoveMember } from "../members/WorkerRemoval";
import { ProjectAdminAction } from "../members/projectAdmin";
import { roleSummary } from "../members/workerProfile";
import { MemberModel } from "../members/MemberModel";
import { displayedModel, type ChangeModel } from "../members/modelChoice";
import { MemberDetection } from "../members/MemberDetection";
import { MemberCliLimits } from "../members/MemberCliLimits";
import type { SetCliLimits } from "../members/cliLimits";
import { MemberPanelTools } from "../members/MemberPanelTools";
import type { SetPanelTools } from "../members/panelTools";
import { MemberEffort } from "../members/MemberEffort";
import type { SetEffort } from "../members/effort";
import { CliSwitch } from "../members/CliSwitch";
import type { SwitchCli } from "../members/memberCli";
import { WorkerProfileEditor } from "../members/WorkerProfileEditor";
import { CliSessionHint } from "../agents/CliSession";
import { useComposerDraft } from "../hooks/useComposerDraft";
import { InterruptedChatRetry } from "../chat/InterruptedChatRetry";
import { RunResult } from "../chat/RunResult";
import { CollaborationHelp, MessageCards } from "../chat/MessageCards";
import { quoteForMessage, type ReplyQuote } from "../chat/chatUi";
import { parseMessageContent, partsToPlainText, projectContentForList } from "../chat/messageContent";
import { isRetiredCard, retiredCardNotice } from "../marketing/markers";
import type { GoalBarState } from "../hooks/useGoalBar";
import type { Group, GroupState, Member, Message, TaskRun } from "../types";
import "./preview.css";
import { causalMessages, presence, referencesIn, resultState } from "../chat/transcript";
import "./transcript.css";

const TABS = [
  ["chat", "◷", "协作"],
  ["versions", "▤", "交付"],
  ["goals", "◎", "目标"],
  ["knowledge", "▧", "项目知识"],
  ["scene", "▦", "场景"],
] as const;

const CHAT_GROUPS_HIDE = new Set(["versions"]);

const AVATAR_TONES = ["", "a", "b", "c"];

export type PreviewWorkbenchProps = {
  sidebar?: Pick<ReturnType<typeof useAppFrame>, "leftMode" | "toggleLeft" | "leftDivider" | "rootStyle">;
  sendKeyMode?: SendKeyMode;
  onSendKeyModeChange?: (mode: SendKeyMode) => void;
  notificationCenter?: React.ReactNode;
  sceneActions?: import("../scene/desk").SceneActions;
  invitationControl?: React.ReactNode;
  leaveControl?: React.ReactNode;
  emptyHome?: React.ReactNode;
  groups: Group[];
  archived: Group[];
  onArchive?: (updated: Group) => void;
  current: GroupState | null;
  onlineUserIds: ReadonlySet<string> | null;
  connected: boolean;
  view: string;
  goalBar: GoalBarState | null;
  goalLabel: string | null;
  goalPage: React.ReactNode;
  knowledgePage: React.ReactNode;
  goalStrip: React.ReactNode;
  pendingGoalChange: boolean;
  senderMemberId: string | null;
  isAdmin: boolean;
  accountName?: string;
  onSelectGroup: (group: Group) => void;
  onCreateGroup: () => void;
  onView: (view: string) => void;
  quote: ReplyQuote | null;
  onQuote: (quote: ReplyQuote | null) => void;
  onSend: (text: string) => Promise<void> | void;
  onAdmin?: (id: string | null) => Promise<string | undefined>;
  onRemove?: RemoveMember;
  configuring?: ReadonlySet<string>;
  onDetect?: (member: Member) => Promise<void>;
  detectingId?: string | null;
  onModel?: ChangeModel;
  onSetCliLimits?: SetCliLimits;
  onSetPanelTools?: SetPanelTools;
  onSetEffort?: SetEffort;
  onSwitchCli?: SwitchCli;
  adminBusy?: boolean;
  onMember: (member: Member) => void;
  onReview: (run: TaskRun, decision: "approved" | "rejected") => void;
  queuePanel: React.ReactNode;
  versionNotice: (text: string, clear: () => void) => React.ReactNode;
  versionMemberId: string | null;
  canChangeRun: (run: TaskRun) => boolean;
  onCancelRun: (run: TaskRun) => void;
  onRetryRun?: (run: TaskRun) => Promise<void>;
  onOpenSettings: () => void;
  onRefresh: () => Promise<void> | void;
};

function timeLabel(ts: number): string {
  return new Intl.DateTimeFormat("zh-CN", { hour: "2-digit", minute: "2-digit" }).format(ts);
}

function dayLabel(ts: number): string {
  const d = new Date(ts);
  return `${d.getMonth() + 1} 月 ${d.getDate()} 日`;
}

function roleLabel(member: Member | undefined): string {
  if (!member) return "";
  if (member.kind === "user" && member.roleDescription === "owner") return "群主";
  return roleSummary(member.roleDescription) || member.adapter || "";
}

function PreviewDialog({ children, onClose }: { children: React.ReactNode; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement | null>(null);
  useEffect(() => {
    const node = ref.current;
    if (node && !node.open) node.showModal();
    return () => node?.close();
  }, []);
  return (
    <dialog
      ref={ref}
      onCancel={(event) => { event.preventDefault(); onClose(); }}
      onClick={(event) => { if (event.target === ref.current) onClose(); }}
    >
      {children}
    </dialog>
  );
}

export function PreviewWorkbench(props: PreviewWorkbenchProps) {
  const {
    groups,
    current,
    onlineUserIds,
    connected,
    goalBar,
    senderMemberId,
    isAdmin,
    onSelectGroup,
    onCreateGroup,
    onView,
    quote,
    onQuote,
    onSend,
    onMember,
    onReview,
    onCancelRun,
    onOpenSettings,
    onRefresh,
  } = props;

  const view = !isAdmin && ["observability", "agent-config"].includes(props.view) ? "chat" : props.view;
  const accountName = props.accountName || (isAdmin ? "管理员" : "群成员");
  const guide = useContext(DesktopGuide);
  const { light, setTheme } = useTheme();
  const [phone, setPhone] = useState(false);
  const [rightTab, setRightTab] = useState<"members" | "queue" | "details">("members");
  const [search, setSearch] = useState("");
  const [showGuide, setShowGuide] = useState(false);
  const composerRef = useRef<HTMLTextAreaElement | null>(null);
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);
  const [memberOpen, setMemberOpen] = useState(false);
  const collapsed = props.sidebar?.leftMode === "rail";
  const toggleGroups = props.sidebar?.toggleLeft;
  const [sidebarOpen, setSidebarOpen] = useState(false);
  const [noRight, setNoRight] = useState(false);
  const [memberViewId, setMemberViewId] = useState<string | null>(null);
  const setMemberView = (member: Member | null) => setMemberViewId(member?.id ?? null);
  const [messageId, selectMessage] = useState<string | null>(null);
  const [runViewId, setRunViewId] = useState<string | null>(null);
  const setRunView = (run: TaskRun | null) => setRunViewId(run?.id ?? null);
  const [mentionOpen, setMentionOpen] = useState(false);
  const [commandsOpen, setCommandsOpen] = useState(false);
  const [noticeOpen, setNoticeOpen] = useState(false);
  const [showArchived, setShowArchived] = useState(!!current?.group.archived);
  useEffect(() => {
    if (current?.group.archived) setShowArchived(true);
  }, [current?.group.id, current?.group.archived]);
  const [toast, setToast] = useState<{ text: string; show: boolean }>({ text: "", show: false });
  const toastTimer = useRef<number | null>(null);
  const showToast = (text: string) => {
    setToast({ text, show: true });
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast((prev) => ({ ...prev, show: false })), 3200);
  };
  const transcriptRef = useRef<HTMLDivElement | null>(null);
  const searchRef = useRef<HTMLInputElement | null>(null);

  const group = current?.group ?? null;
  useEffect(() => {
    selectMessage(null);
    setRunViewId(null);
  }, [group?.id]);
  useEffect(() => {
    setMemberViewId(null);
    setNoticeOpen(false);
    setMentionOpen(false);
    setCommandsOpen(false);
  }, [group?.id, group?.archived]);
  const canChangeRun = (run: TaskRun) => !group?.archived && props.canChangeRun(run);
  const queuePanel = !group?.archived && props.queuePanel;
  const members = current?.members ?? [];
  const checkDraft = useComposerDraft(group?.id, draft, setDraft, members, false);
  // Keep historical identities for messages, but never offer inactive members in the roster.
  const activeMembers = members.filter(member => member.isActive);
  const inactiveWorkers = isAdmin && group && props.onRemove
    ? members.filter(member => !member.isActive && canRemoveWorker(group, member)) : [];
  const memberView = [...activeMembers, ...inactiveWorkers].find(member => member.id === memberViewId);
  const memberBusy = memberView && (props.detectingId === memberView.id || props.configuring?.has(memberView.id));
  const messages = current?.messages ?? [];
  const runs = current?.runs ?? [];
  const isChatGroup = group?.groupKind === "chat";
  const { onRetryRun } = props;
  const isGuideGroup = guide && isChatGroup && group?.isSystem;
  const agents = activeMembers.filter((m) => m.kind === "agent" || (isGuideGroup && m.kind === "chatbot"));
  const people = activeMembers.filter((m) => m.kind === "user" || (!isGuideGroup && m.kind === "chatbot"));

  const executing = current?.queue?.running;
  const liveOutputId = executing && runs.find(run =>
    run.id === executing.runId && run.agentMemberId === executing.agentMemberId,
  )?.outputMessageId;
  const myMessages = useMemo(
    () =>
      causalMessages(messages, runs).filter((message) => {
        return message.status !== "streaming" || message.senderMemberId === senderMemberId || message.id === liveOutputId;
      }),
    [messages, runs, senderMemberId, liveOutputId],
  );

  useEffect(() => {
    const node = transcriptRef.current;
    if (node) node.scrollTop = node.scrollHeight;
  }, [current?.group.id, messages.length]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        if (collapsed && !phone && window.innerWidth > 720) toggleGroups?.();
        setSidebarOpen(true);
        requestAnimationFrame(() => searchRef.current?.focus());
      }
      if (event.key === "Escape") {
        setSidebarOpen(false);
        setMemberOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [collapsed, phone, toggleGroups]);

  const matches = (g: Group) => g.name.toLowerCase().includes(search.toLowerCase());
  const archivedGroups = props.archived.filter(matches);
  const groupRow = (g: Group) => {
    const active = g.id === group?.id;
    return <div className="group-entry" key={g.id}>
      <button type="button" data-group-id={g.id} className={`group${active ? " active" : ""}`}
        onClick={() => { onSelectGroup(g); setSidebarOpen(false); }}>
        <span className="groupIcon"><GroupAvatar group={g} fallback={g.groupKind === "chat" ? "☕" : "◈"} /></span>
        <span>{g.name}<small>{g.groupKind === "chat" ? "人与 Agent 的轻松交流" : "多 Agent 协作工作台"}</small></span>
        {active && <b />}
        {(g.unreadCount ?? 0) > 0 && <em>{g.unreadCount}</em>}
      </button>
      <ArchiveControl group={g} onArchive={props.onArchive && (updated => {
        if (updated.archived) setShowArchived(true);
        props.onArchive?.(updated);
      })} />
    </div>;
  };

  const send = async () => {
    const text = draft;
    if (!group || group.archived || !text.trim() || sending) return;
    setSending(true);
    try {
      checkDraft();
      await onSend(text);
      setDraft((value) => value === draft ? "" : value);
    } catch (reason) {
      if (!versionSendError(reason)) showToast(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setSending(false);
    }
  };

  const toggleRight = () => {
    if (phone || window.innerWidth <= 1020) {
      setMemberOpen((open) => !open);
    } else {
      setNoRight((open) => !open);
    }
  };

  const runFor = (message: Message) => runs.find((run) => run.outputMessageId === message.id);
  const runView = runs.find(run => run.id === runViewId);
  const selectedMessage = messages.find(message => message.id === messageId &&
    !isRetiredCard(message, members.find(member => member.id === message.senderMemberId)));
  const selectedRun = selectedMessage && runFor(selectedMessage);
  const activeRuns = runs.filter((run) => run.status === "running" || run.status === "queued");

  return (
    <div className={`pv-root${light ? " light" : ""}`}>
      <div className="review">
        <span>
          <b>DESIGN PREVIEW</b>
          <i />
          ohMyWorkPanel / UI &amp; UX 01
        </span>
        <div>
          <span className="sample">演示数据 · 操作仅在此页面生效</span>
          <button type="button" id="mobilePreview" onClick={() => setPhone((v) => !v)}>
            {phone ? "▣" : "▯"} <span>{phone ? "桌面预览" : "手机预览"}</span>
          </button>
          <button type="button" id="theme" onClick={() => setTheme(light ? "dark" : "light")}>
            ◐ <span>切换主题</span>
          </button>
          <button type="button" id="guideBtn" onClick={() => setShowGuide(true)}>设计说明 ↗</button>
        </div>
      </div>

      <div className={`app${phone ? " phone" : ""}${noRight ? " noRight" : ""}`} id="app"
        data-groups={collapsed ? "collapsed" : "expanded"} style={props.sidebar?.rootStyle}>
        <nav className="rail">
          <div className="logo">w<span>•</span></div>
          {toggleGroups && <button type="button" className="railItem group-toggle"
            aria-label={collapsed ? "展开群列表" : "收起群列表"} aria-expanded={!collapsed}
            title={collapsed ? "展开群列表" : "收起群列表"} onClick={toggleGroups}>
            {collapsed ? "»" : "«"}
          </button>}
          <button type="button" className={`railItem${view === "chat" ? " selected" : ""}`} title="工作台" onClick={() => onView("chat")}>▦</button>
          {isAdmin && <button type="button" className={`railItem${view === "agent-config" ? " selected" : ""}`} title="Agent 环境" onClick={() => onView("agent-config")}>♧</button>}
          {isAdmin && <button type="button" className={`railItem${view === "observability" ? " selected" : ""}`} title="可观测" onClick={() => onView("observability")}>▥</button>}
          <div className="railBottom">
            <button type="button" className={`railItem${view === "settings" ? " selected" : ""}`} title="设置" onClick={onOpenSettings}>⚙</button>
            <div className="avatar you">{accountName.slice(0, 1)}</div>
          </div>
        </nav>

        <aside className={`sidebar${sidebarOpen ? " open" : ""}`}>
          <div className="brand">ohMyWorkPanel<span>LOCAL WORKSPACE</span></div>
          <button type="button" className="mobileOnly close-groups" aria-label="关闭群列表"
            onClick={() => setSidebarOpen(false)}>×</button>
          <div className="sideHeading">
            工作空间 {isAdmin && <button type="button" title="创建群" onClick={onCreateGroup}>＋</button>}
          </div>
          <label className="search">
            ⌕ <input ref={searchRef} placeholder="查找群组" value={search} onChange={(e) => setSearch(e.target.value)} />
            <kbd>⌘ K</kbd>
          </label>
          <div className="groupList">
            {groups.filter(g => !g.archived && matches(g)).map(groupRow)}
            {archivedGroups.length > 0 && <>
              <button type="button" className="archived-toggle" aria-label="已归档" aria-expanded={showArchived}
                onClick={() => setShowArchived(value => !value)}>{showArchived ? "▾" : "▸"} 已归档（{archivedGroups.length}）</button>
              {showArchived && archivedGroups.map(groupRow)}
            </>}
          </div>
          <div className="sideHeading sub">工作台</div>
          {props.notificationCenter}
          {isAdmin && <button type="button" className="sideLink" onClick={() => { setSidebarOpen(false); onView("agent-config"); }}>♧ Agent 环境 <em>{agents.length}</em></button>}
          {isAdmin && <button type="button" className="sideLink" onClick={() => { setSidebarOpen(false); onView("observability"); }}>▥ 平台日志</button>}
          <div className="sidebarFooter">
            <div className="server"><span className="dot" /> 本地服务运行中 <small>v2.1.2</small></div>
            <div className="profile">
              <div className="avatar you">{accountName.slice(0, 1)}</div>
              <div>{accountName}<small>{isAdmin ? "平台管理员" : "群成员"}</small></div>
              <button type="button" aria-label="设置" onClick={() => {
                setSidebarOpen(false);
                onOpenSettings();
              }}>设置</button>
            </div>
          </div>
          {props.sidebar && !collapsed && <Divider {...props.sidebar.leftDivider} />}
        </aside>

        <main>
          <header className="header">
            <button type="button" className="icon mobileOnly" title="打开群列表" onClick={() => setSidebarOpen((v) => !v)}>☰</button>
            <div className="projectIcon">{group ? <GroupAvatar group={group} fallback="◈" /> : "◈"}</div>
            <div className="group-title">
              <h1>{group?.name ?? "未选择群"} <span>{isChatGroup ? "聊天群" : "项目群"}</span></h1>
              <p>{isGuideGroup ? "引导群 · 未绑定工作目录" : !isAdmin ? "使用群内已配置的 Agent" : `⌁ ${group?.workspacePath ?? "/workspace"}`}</p>
            </div>
            <div className="headRight">
              <span className="connected"><span className="dot" /> {connected ? "已连接" : "连接中"}</span>
              <button type="button" className="icon" title="群公告" aria-label="群公告" disabled={!group} onClick={() => setNoticeOpen(true)}>⚑</button>
              <button type="button" className="membersBtn" aria-label="群成员" onClick={() => {
                setRightTab("members");
                if ((phone || window.innerWidth <= 1020) && rightTab !== "members") setMemberOpen(true);
                else toggleRight();
              }}>
                {agents.slice(0, 3).map((a, index) => (
                  <span key={a.id} className={`tinyAv ${AVATAR_TONES[index % 4]}`}><ProfileAvatar member={a} /></span>
                ))}
                <span>{activeMembers.length} 位成员</span>
              </button>
              {!isGuideGroup && <button type="button" className="icon" title="群设置" aria-label="群设置" disabled={!group} onClick={() => setNoticeOpen(true)}>⋯</button>}
            </div>
          </header>

          <div className="tabs" id="tabs">
            {!props.emptyHome && TABS.filter(([id]) => id === "knowledge" ? props.knowledgePage : id === "goals" ? props.goalLabel : !(isChatGroup && CHAT_GROUPS_HIDE.has(id))).map(([id, icon, label]) => (
              <button type="button" key={id} aria-label={id === "knowledge" ? label : undefined} className={view === id ? "active" : ""} onClick={() => onView(id)}>
                <span>{icon}</span>{id === "goals" ? props.goalLabel : label}
              </button>
            ))}
          </div>

          <div id="content">
            {view !== "chat" && executing?.warningId && queuePanel}
            {props.emptyHome && view !== "settings" ? props.emptyHome : view === "chat" ? (
              <>
                {isGuideGroup && isAdmin && <GuideNextStep members={activeMembers} adminId={group?.adminMemberId}
                  allowDraft={!draft && !quote && !sending} fill={value => setDraft(prev => prev || value)}
                  onCreate={onCreateGroup} />}
                {!isChatGroup && (
                  <div className="summary">
                    <span style={{ color: "var(--accent)" }}>◉</span>
                    <strong>{goalBar?.versionName ?? "项目交付"}</strong>
                    <span className="tag green">{goalBar?.total ? `Wave ${goalBar.done} / ${goalBar.total} 已完成` : "尚无 Wave"}</span>
                    <div className="progress"><i style={{ width: `${goalBar?.total ? Math.round((goalBar.done / goalBar.total) * 100) : 0}%` }} /></div>
                    <button type="button" onClick={() => onView("versions")}>查看交付 →</button>
                  </div>
                )}
                {props.pendingGoalChange && props.goalStrip}
                {queuePanel}
                <div className="transcript" ref={transcriptRef}>
                  {messages.length > 0 && <div className="dateLine">今天 · {dayLabel(messages[messages.length - 1].createdAt)}</div>}
                  {myMessages.map((message) => {
                    const sender = members.find((m) => m.id === message.senderMemberId);
                    if (isRetiredCard(message, sender)) {
                      return <article key={message.id} className="message">
                        <div className="messageBody">
                          <strong><ProfileName member={sender} /></strong>
                          <div className="bubble">{retiredCardNotice}</div>
                        </div>
                      </article>;
                    }
                    const run = runFor(message);
                    const own = message.senderMemberId === senderMemberId;
                    const { failed, reviewable } = resultState(message, run);
                    const streaming = !failed && (run ? run.status === "running" || run.status === "queued" : message.status === "streaming");
                    const avatarTone = own ? "you" : AVATAR_TONES[(members.findIndex((m) => m.id === message.senderMemberId) % 3) + 1] || "a";
                    const decision = current?.reworks?.[run?.id ?? message.parentRunId ?? ""]?.decision;
                    const reply = !group?.archived && !decision && !streaming ? quoteForMessage(message, sender) : null;
                    const projected = projectContentForList(message.content);
                    const displayText = parseMessageContent(projected.content)?.parts
                      .map(part => part.text).join("\n") ?? projected.content;
                    const references = streaming ? [] : referencesIn(displayText);
                    return (
                      <article key={message.id} className={`message${own ? " user" : ""}`}>
                        <div className={`avatar ${avatarTone}`}><ProfileAvatar member={sender} /></div>
                        <div className="messageBody">
                          <div className="messageMeta">
                            <strong><ProfileName member={sender} /></strong>
                            <small>{roleLabel(sender)}</small>
                            {sender?.adapter && <span className="tag">{sender.adapter}</span>}
                            <time>{timeLabel(message.createdAt)}</time>
                          </div>
                          <div
                            className="bubble"
                            style={{ cursor: "pointer" }}
                            onClick={(event) => {
                              if ((event.target as Element).closest("a,button,summary")) return;
                              selectMessage(message.id);
                              setRightTab("details");
                              if (window.innerWidth <= 1020) setMemberOpen(true);
                            }}
                          >
                            {message.hasThinking && group && (
                              <LazyChannelPart groupId={group.id} messageId={message.id}
                                channel="thinking" label="思考过程" streaming={streaming} />
                            )}
                            {message.hasArtifact && group && (
                              <LazyChannelPart groupId={group.id} messageId={message.id}
                                channel="artifact" label="工具日志" streaming={streaming} />
                            )}
                            {displayText.trim() ? (!streaming && displayText.length > 1000 ?
                              <details className="longReply">
                                <summary><span>{Array.from(displayText.slice(0, 220)).slice(0, 160).join("")}… · 展开完整原文</span><span>收起原文</span></summary>
                                <MarkdownBlock text={displayText} members={members} />
                              </details> : <MarkdownBlock text={displayText} members={members} />)
                              : streaming ? "…" : !failed && <p>未提供正文{run?.status === "completed" ? "。运行已结束，请群管理员查看下方交付结果，核对文件后再验收。" : "。"}</p>}
                            {references.length > 0 && <details className="messageRefs">
                              <summary>路径与校验值（{references.length}）</summary>
                              {references.map(value => <button type="button" key={value} onClick={async () => {
                                try { await navigator.clipboard.writeText(value); showToast("已复制"); }
                                catch { showToast("复制失败，请手动选择原文"); }
                              }}>复制 · <code>{value}</code></button>)}
                            </details>}
                            {failed && <div className="failureNotice" role="note">
                              <strong>执行失败</strong> · {run?.errorMessage?.trim() || "未提供失败原因"}
                              <p>{run?.errorMessage?.includes("工作区") && "请先检查成员工作区是否位于群目录内。"}
                                {run && canChangeRun(run) && queuePanel ? "请在队列中查看可用的重试或更换 Agent 操作。" : "请联系任务发起人或管理员确认后续处理。"}
                              </p>
                            </div>}
                            {streaming && (
                              <div className="runLine">
                                <span className="dot" />
                                {run?.status === "queued" ? "排队中" : "运行中"}
                                {run?.phase && <span>· {PHASE_LABEL[run.phase] ?? run.phase}</span>}
                                {run && (
                                  <button type="button" style={{ color: "var(--dim)", fontSize: 9, marginLeft: "auto" }} onClick={() => setRunView(run)}>
                                    查看详情 ↗
                                  </button>
                                )}
                              </div>
                            )}
                            {!streaming && !failed && run && (
                              <div className="runLine">
                                <span className="dot" />
                                <span>{run.status === "interrupted" ? "已中断" : run.status === "cancelled" ? "已停止" :
                                  run.status === "failed" ? "失败" : run.status === "changes_requested" ? "需修改" :
                                  run.status === "awaiting_review" ? "待审阅" : "执行完成"}</span>
                                <span>·</span> {timeLabel(run.completedAt ?? message.createdAt)}
                                {reviewable && run.reviewStatus && (
                                  <span style={{ marginLeft: "auto" }}>
                                    {run.reviewStatus === "approved" ? "✓ 已审阅" : run.reviewStatus === "pending" ? "等待审阅" : "需修改"}
                                  </span>
                                )}
                              </div>
                            )}
                          </div>
                          {!decision && !streaming && message.parentRunId && (
                            <AppendedInstructions entries={current?.queue?.appendHistory?.[message.parentRunId]} />
                          )}
                          {!decision && <MessageCards message={message} members={members} state={current} />}
                          {run && current && <RunResult run={run} scope={current} onOpenRun={setRunView} />}
                          {onRetryRun && isChatGroup && !decision && !own && !streaming && run?.status === "interrupted" && canChangeRun(run) && (
                            <InterruptedChatRetry key={run.id} onRetry={() => onRetryRun(run)} />
                          )}
                          {!decision && !own && !streaming && (
                            <div className="messageTools">
                              {reviewable && run?.reviewStatus === "pending" && canChangeRun(run) && <>
                                <button type="button" className="review-choice" onClick={() => onReview(run, "approved")}>✓ 通过审阅</button>
                                <button type="button" className="review-choice" onClick={() => onReview(run, "rejected")}>↺ 要求修改</button>
                              </>}
                              {reply && (
                                <button type="button" className="chat-reply" onClick={() => {
                                  onQuote(reply);
                                  composerRef.current?.focus();
                                }}>引用回复</button>
                              )}
                              {displayText.trim() && <button type="button" onClick={async () => {
                                try { await navigator.clipboard.writeText(displayText); showToast("已复制消息内容"); }
                                catch { showToast("复制失败，请手动选择原文"); }
                              }}>▢ 复制原文</button>}
                            </div>
                          )}
                        </div>
                      </article>
                    );
                  })}
                  {!group?.archived && messages.length === 0 && (
                    <div className="empty">
                      <h3>{isChatGroup ? "今天有什么新想法？" : "发布第一个任务"}</h3>
                      <p>{isChatGroup ? "在这里和你的 Agent 同事轻松聊聊。" : "在下方 @ 一位 Agent，开始协作。"}</p>
                    </div>
                  )}
                </div>
                {group?.archived ? <ArchivedNotice /> : <div className="composerWrap">
                  {props.versionNotice(draft, () => setDraft(value => value === draft ? "" : value))}
                  {quote && (
                    <div className="chat-reply-preview">
                      <span>引用 {quote.author}：{quote.excerpt}</span>
                      <button type="button" aria-label="取消引用" onClick={() => onQuote(null)}>×</button>
                    </div>
                  )}
                  <div className="composer">
                    <textarea
                      ref={composerRef}
                      disabled={!group}
                      placeholder="发布一个任务，@ 你的 Agent 同事…"
                      aria-label="消息内容"
                      value={draft}
                      onChange={(e) => setDraft(e.target.value)}
                      onKeyDown={(e) => {
                        if (!e.nativeEvent.isComposing &&
                            shouldSendOnKey(props.sendKeyMode ?? "enter", e.key, e.shiftKey, e.ctrlKey, e.metaKey)) {
                          e.preventDefault();
                          void send();
                        }
                      }}
                    />
                    <div className="composerTools">
                      <button type="button" title="提及成员" onClick={() => setMentionOpen(true)}>＠</button>
                      <button type="button" title="命令菜单" onClick={() => setCommandsOpen(true)}>/</button>
                      <CollaborationHelp />
                      {isAdmin && <button type="button" title="OCR" onClick={() => showToast("OCR 入口示意：提取图片文字后填入草稿")}>▧</button>}
                      <span style={{ height: 12, width: 1, background: "var(--border)" }} />
                      <small>默认响应：{members.find((a) => a.id === group?.adminMemberId && availableMember(a))?.displayName ?? "未设置"}</small>
                      <button type="button" className="send" disabled={!group || sending} onClick={() => void send()}>发送 ↑</button>
                    </div>
                  </div>
                  <div className="composerFoot">
                    <span>{sendKeyHint(props.sendKeyMode ?? "enter")}</span>
                    <span>⌁ 草稿仅保存在本次会话</span>
                  </div>
                </div>}
              </>
            ) : (() => {
              const pageProps = {
                sendKeyMode: props.sendKeyMode,
                onSendKeyModeChange: props.onSendKeyModeChange,
                isAdmin,
                group,
                members,
                runs,
                onlineUserIds,
                senderMemberId,
                goalBar,
                onView,
                onMember: (member: Member) => { setMemberView(member); onMember(member); },
                onRefresh,
              };
              switch (view) {
                case "versions":
                  return !isChatGroup && group ?
                    <DeliveryPage key={"versions-" + group.id} {...pageProps} senderMemberId={props.versionMemberId} /> : null;
                case "knowledge":
                  return props.knowledgePage;
                case "goals":
                  return props.goalPage;
                case "scene":
                  return current ? <ScenePage actions={props.sceneActions} key={current.group.id} {...pageProps} viewerId={props.versionMemberId} state={current} /> : null;
                case "agent-config":
                  return <AgentsPage {...pageProps} />;
                case "observability":
                  return <LogsPage {...pageProps} />;
                case "settings":
                  return <SettingsPage {...pageProps} />;
                default:
                  return (
                    <div className="pageScroll">
                      <div className="pageHeading">
                        <div><div className="overline">WORKBENCH</div><h2>该页暂未迁移</h2><p>请从左侧导航选择已迁移的页面。</p></div>
                        <button type="button" className="secondary" onClick={() => onView("chat")}>返回协作 ↗</button>
                      </div>
                    </div>
                  );
              }
            })()}
          </div>
        </main>

        <aside className={`inspector${memberOpen ? " open" : ""}`}>
          <div className="rightTabs">
            <button type="button" className={rightTab === "members" ? "active" : ""} onClick={() => setRightTab("members")}>成员 <small>{activeMembers.length}</small></button>
            <button type="button" className={rightTab === "queue" ? "active" : ""} onClick={() => setRightTab("queue")}>{group?.archived ? "历史" : "队列"} <small>{group?.archived ? runs.length : activeRuns.length}</small></button>
            <button type="button" className={rightTab === "details" ? "active" : ""} onClick={() => setRightTab("details")}>详情</button>
          </div>
          <div id="rightContent">
            {rightTab === "members" && (
              <>
                {props.leaveControl}
                <div className="eyebrow">AGENTS <span>{agents.length} 位</span></div>
                {agents.map((agent, index) => {
                  const active = activeRuns.find((run) => run.agentMemberId === agent.id);
                  return (
                    <button type="button" key={agent.id} className="memberRow" onClick={() => { setMemberView(agent); onMember(agent); }}>
                      <div className={`avatar ${AVATAR_TONES[(index % 3) + 1]}`}><ProfileAvatar member={agent} /></div>
                      <div className="memberInfo">
                        {agent.displayName}
                        {agent.id === group?.adminMemberId && <span className="tag">管理员</span>}
                        <small>{roleLabel(agent)}</small>
                        <div className={`memberStatus${active ? "" : " idle"}`}>
                          {agent.runtimeStatus === "retiring" ? "待移除 · 当前任务继续执行" :
                            unsupportedWorker(agent) ? "接入已停用" : blockedRuntime(agent) ? blockedRuntime(agent)?.label :
                            active ? (active.status === "queued" ? "排队中" : "正在执行任务") : "空闲 · 随时待命"}
                        </div>
                      </div>
                    </button>
                  );
                })}
                {!isGuideGroup && isAdmin && <button type="button" className="addMember" onClick={onCreateGroup}>＋ 新建群组</button>}
                {props.invitationControl}
                <div className="eyebrow">PEOPLE <span>{people.length} 位</span></div>
                {people.map((person, index) => {
                  const state = presence(person, onlineUserIds);
                  return (
                    <button type="button" key={person.id} className="memberRow" data-online={state === "在线" && !blockedRuntime(person) && person.runtimeStatus !== "retiring"} onClick={() => { setMemberView(person); onMember(person); }}>
                      <div className={`avatar ${index === 0 ? "you" : ""}`}><ProfileAvatar member={person} /></div>
                      <div className="memberInfo">
                        <ProfileName member={person} />
                        <small>{person.runtimeStatus === "retiring" ? "待移除 · 当前任务继续执行" :
                          blockedRuntime(person) ? blockedRuntime(person)?.label :
                          [roleLabel(person), state].filter(Boolean).join(" · ")}</small>
                      </div>
                    </button>
                  );
                })}
                {inactiveWorkers.length > 0 && <details>
                  <summary>已停用成员（{inactiveWorkers.length}）</summary>
                  {inactiveWorkers.map(worker => (
                    <button type="button" className="memberRow" key={worker.id} onClick={() => setMemberView(worker)}>
                      {worker.displayName}
                    </button>
                  ))}
                </details>}
                {!props.pendingGoalChange && props.goalStrip}
              </>
            )}
            {rightTab === "queue" && (current?.group.archived ? (
              <ArchivedRuns state={current} onOpen={setRunView} />
            ) : (
              <>
                <div className="eyebrow">CURRENT RUNS <span>当前群</span></div>
                {activeRuns.length === 0 && <div className="empty">当前没有排队或运行中的任务</div>}
                {activeRuns.map((run) => {
                  const agent = members.find((m) => m.id === run.agentMemberId);
                  return (
                    <div key={run.id} className="rightCard" style={{ margin: "0 0 13px" }}>
                      <div className="panelHead" style={{ marginBottom: 8 }}>
                        <h4>{agent?.displayName ?? "Agent"}</h4>
                        <span className={`tag ${run.status === "running" ? "blue" : ""}`}>{run.status === "running" ? "运行中" : "排队中"}</span>
                      </div>
                      <p>{run.phase || "等待执行"}</p>
                      <button type="button" className="secondary" style={{ marginTop: 13 }} onClick={() => setRunView(run)}>执行详情 ↗</button>
                    </div>
                  );
                })}
              </>
            ))}
            {rightTab === "details" && (
              <>
                <div className="eyebrow">CONTEXT / DETAILS</div>
                {selectedMessage ? (
                  <>
                    <div className="rightCard">
                      <div className="panelHead" style={{ marginBottom: 8 }}>
                        <h4>{members.find((m) => m.id === selectedMessage.senderMemberId)?.displayName ?? "已移除成员"}</h4>
                        <small className="muted">{timeLabel(selectedMessage.createdAt)}</small>
                      </div>
                      <p>{partsToPlainText(projectContentForList(selectedMessage.content).content).slice(0, 160) || "（空消息）"}</p>
                      <footer>
                        <span>{selectedMessage.status}</span>
                        <button type="button" style={{ fontSize: 9, color: "var(--accent)", padding: 0 }} onClick={() => { selectMessage(null); }}>清除选择</button>
                      </footer>
                    </div>
                    {selectedRun && (
                      <div className="rightCard">
                        <h4>关联运行</h4>
                        <p>状态：{selectedRun.status}<br />阶段：{selectedRun.phase || "—"}</p>
                        {current && <RunResult run={selectedRun} scope={current} onOpenRun={setRunView} detail />}
                        <button type="button" className="secondary" onClick={() => setRunView(selectedRun)}>执行详情 ↗</button>
                      </div>
                    )}
                  </>
                ) : (
                  <div className="rightCard">
                    <h4>{group?.name ?? "未选择群"}</h4>
                    <p>选中一条消息、任务或成员，在此查看关联信息。</p>
                  </div>
                )}
                <div className="rightCard">
                  <h4>项目公告</h4>
                  <p>{group?.announcement?.trim() || "群公告尚未设置。"}</p>
                </div>
              </>
            )}
          </div>
          <div className="rightFoot"><span className="dot" /> 所有 Agent 状态已同步 <span>v2.1.2</span></div>
        </aside>
      </div>

      {mentionOpen && (
        <PreviewDialog onClose={() => setMentionOpen(false)}>
          <div className="modalTop"><h2>提及成员</h2><button type="button" onClick={() => setMentionOpen(false)}>×</button></div>
          <p>选择一位 Agent 加入当前任务。</p>
          <div className="buttonRow">
            {activeMembers.filter(dispatchableMember).map((agent) => (
              <button type="button" key={agent.id} className="secondary" onClick={() => { setDraft((prev) => `${prev}${/\S$/.test(prev) ? " " : ""}@${agent.displayName} `); setMentionOpen(false); }}>@{agent.displayName}</button>
            ))}
          </div>
        </PreviewDialog>
      )}
      {commandsOpen && (
        <PreviewDialog onClose={() => setCommandsOpen(false)}>
          <div className="modalTop"><h2>命令入口</h2><button type="button" onClick={() => setCommandsOpen(false)}>×</button></div>
          <p>导航示例；命令清单以现有 contrib 注册表为准。</p>
          <div className="buttonRow">
            {!isChatGroup && <button type="button" className="secondary" onClick={() => { onView("versions"); setCommandsOpen(false); }}>/ 交付</button>}
            {props.goalLabel && <button type="button" className="secondary" onClick={() => { onView("goals"); setCommandsOpen(false); }}>/ {props.goalLabel}</button>}
            {isAdmin && <button type="button" className="secondary" onClick={() => { onView("agent-config"); setCommandsOpen(false); }}>/ Agent 环境</button>}
          </div>
        </PreviewDialog>
      )}
      {runView && (
        <PreviewDialog onClose={() => setRunView(null)}>
          <div className="modalTop"><h2>RUN-{runView.id.slice(0, 6).toUpperCase()} · 执行详情</h2><button type="button" onClick={() => setRunView(null)}>×</button></div>
          <span className={`tag ${runView.status === "running" ? "blue" : runView.status === "failed" ? "amber" : "green"}`}>{runView.status}</span>
          <p>
            执行者：{members.find((m) => m.id === runView.agentMemberId)?.displayName ?? "Agent"}<br />
            阶段：{runView.phase || "—"}<br />
            深度：{runView.depth} · 父任务：{runView.parentRunId?.slice(0, 6) ?? "无"}<br />
            开始：{runView.startedAt ? timeLabel(runView.startedAt) : "—"} · 完成：{runView.completedAt ? timeLabel(runView.completedAt) : "—"}
          </p>
          {current && <RunResult run={runView} scope={current} onOpenRun={setRunView} detail />}
          {["running", "queued"].includes(runView.status) && canChangeRun(runView) && (
            <button type="button" className="secondary" onClick={() => { onCancelRun(runView); setRunView(null); }}>取消运行</button>
          )}
        </PreviewDialog>
      )}
      {noticeOpen && group && createPortal(
        <Modal title={isChatGroup ? "群公告" : "项目群规则"} onClose={() => setNoticeOpen(false)}>
          {!isGuideGroup && <GroupProfileSettings key={group.id} group={group} />}
          {!isGuideGroup && <GroupWorkspace group={group} members={members} runs={runs} isAdmin={isAdmin} />}
          {isGuideGroup ? <p>{group.announcement?.trim() || "群公告尚未设置。"}</p> : (
            <GroupRulesView key={group.id} group={group} members={members} onSaved={() => {
              void Promise.resolve(onRefresh()).catch(() => showToast("公告已保存，请刷新群信息"));
            }} />
          )}
        </Modal>, document.body,
      )}
      {memberView && (
        <PreviewDialog onClose={() => setMemberView(null)}>
          <div className="modalTop"><h2>{memberView.displayName} · 成员详情</h2><button type="button" onClick={() => setMemberView(null)}>×</button></div>
          <div className="buttonRow">
            <span className="avatar"><ProfileAvatar member={memberView} /></span>
            {memberView.runtimeStatus === "retiring"
              ? <span role="status" className="tag amber">待移除 · 当前任务继续执行</span>
              : unsupportedWorker(memberView) ? <span className="tag">接入已停用</span>
              : blockedRuntime(memberView) ? <span className="tag amber">{blockedRuntime(memberView)?.label}</span>
              : !memberView.isActive ? <span className="tag">已停用</span>
              : <span className="tag green">● {memberView.kind === "agent" ? (memberView.runtimeStatus === "ready" ? "就绪" : "待检测") : "成员"}</span>}
            <span className="tag">{memberView.kind === "agent" ? "Agent 同事" : memberView.kind === "chatbot" ? "ChatBot" : "人类成员"}</span>
          </div>
          <p className="worker-role">角色：{memberView.roleDescription || "—"}{memberView.id === group?.adminMemberId ? " · 群管理员 Agent" : ""}</p>
          {isAdmin && <label className="formLabel">工作区<input value={memberView.workspacePath || group?.workspacePath || ""} readOnly /></label>}
          <label className="formLabel">适配器 / 模型<input value={`${memberView.adapter ?? "—"} · ${displayedModel(memberView.model) || "默认模型"}`} readOnly /></label>
          <CliSessionHint member={memberView} />
          {group && <MemberDetection member={memberView} group={group} isAdmin={isAdmin}
            detecting={props.detectingId === memberView.id} busy={memberBusy}
            onDetect={props.onDetect && (target => void props.onDetect?.(target).catch(() => showToast("检测失败，请检查配置后重新检测。")))} />}
          {group && <MemberModel group={group} member={memberView} runs={runs} isAdmin={isAdmin}
            busy={memberBusy} onModel={props.onModel} />}
          {group && <MemberCliLimits group={group} member={memberView} runs={runs} isAdmin={isAdmin}
            busy={memberBusy} onSetCliLimits={props.onSetCliLimits} />}
          {group && <MemberPanelTools group={group} member={memberView} runs={runs} isAdmin={isAdmin}
            busy={memberBusy} onSetPanelTools={props.onSetPanelTools} />}
          {group && <MemberEffort group={group} member={memberView} runs={runs} isAdmin={isAdmin}
            busy={memberBusy} onSetEffort={props.onSetEffort} />}
          {group && <CliSwitch group={group} member={memberView} runs={runs} isAdmin={isAdmin}
            busy={memberBusy} onSwitchCli={props.onSwitchCli} />}
          {group && <WorkerProfileEditor group={group} member={memberView} isAdmin={isAdmin} runs={runs} onRefresh={onRefresh} />}
          {isAdmin && group && props.onAdmin && (
            <ProjectAdminAction key={memberView.id} member={memberView} group={group} onAdmin={props.onAdmin} busy={props.adminBusy} />
          )}
          {isAdmin && group && props.onRemove && (
            <WorkerRemoval key={"remove-" + memberView.id} member={memberView} group={group} onRemove={props.onRemove} />
          )}
          <button type="button" className="primary" onClick={() => setMemberView(null)}>关闭</button>
        </PreviewDialog>
      )}
      <div id="toast" className={toast.show ? "show" : ""}>{toast.text}</div>
      {showGuide && (
        <PreviewDialog onClose={() => setShowGuide(false)}>
          <div className="modalTop"><h2>设计说明 / Workbench 01</h2><button type="button" onClick={() => setShowGuide(false)}>×</button></div>
          <div className="overline">CALM SPACE. CLEAR PROGRESS.</div>
          <p>群是稳定的协作空间；中心区域服务当前任务，上下文在右侧渐进展开。</p>
          <div className="designList">
            <div><strong>01 · 群是稳定的协作空间</strong><small>项目、成员、版本和目标共用同一上下文。</small></div>
            <div><strong>02 · 看得见谁在做什么</strong><small>运行状态、角色与队列直接可见。</small></div>
            <div><strong>03 · 人在关键节点拍板</strong><small>管理员提交达成证据，由用户终验。</small></div>
            <div><strong>04 · 渐进迁移</strong><small>保留 React、语义 token、双端 API 与插件边界。</small></div>
          </div>
          <button type="button" className="primary" onClick={() => setShowGuide(false)}>知道了</button>
        </PreviewDialog>
      )}
    </div>
  );
}
