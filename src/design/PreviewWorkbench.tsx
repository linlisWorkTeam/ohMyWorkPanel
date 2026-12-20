// Shared desktop and web workspace. Keep platform pages independent of the active group.
import { Fragment, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";

import { ProfileAvatar, ProfileName } from "../accounts/MemberProfile";
import { createPortal } from "react-dom";
import { Icon, IconButton, Modal } from "../components/ui";
import { WorkspaceNavigation } from "./WorkspaceNavigation";
import { useWorkbenchPanels } from "./useWorkbenchPanels";
import { RunSummary } from "../chat/RunSummary";
import { markdownExcerpt } from "../chat/markdownLite";
import { MessageReferences } from "../chat/MessageReferences";
import { useReadingPosition } from "../chat/useReadingPosition";
import { versionSendError } from "../workflow/versionOwnership";
import { ArchivedRuns } from "../groups/ArchivedRuns";
import { GroupWorkspace } from "../groups/GroupWorkspace";
import { GroupRulesView } from "../groups/GroupRulesView";
import { ArchivedNotice } from "../groups/ArchiveControl";
import { GroupAvatar, GroupProfileSettings } from "../groups/GroupProfileSettings";
import { sendKeyHint, shouldSendOnKey, type SendKeyMode } from "../chat/sendKey";
import type { useAppFrame } from "../components/ui";
import { useTheme } from "../theme";
import { AgentsPage, DeliveryPage, LogsPage, ScenePage, SettingsPage } from "./PreviewPages";

import { DesktopGuide } from "../accounts/desktopSetup";
import { GuideNextStep } from "../accounts/GuideNextStep";
import { LazyChannelPart, MarkdownBlock } from "../components/furniture";
import { PHASE_LABEL } from "../components/uiShared";
import { AppendedInstructions } from "../chat/RunControls";
import { canRemoveWorker } from "../members/retirement";
import { unsupportedWorker, dispatchableMember, blockedRuntime } from "../members/memberForm";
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
import { isRetiredCard, retiredCardNotice } from "../marketing/markers";
import type { GoalBarState } from "../hooks/useGoalBar";
import type { Group, GroupState, Member, Message, TaskRun } from "../types";
import "./preview.css";
import { causalMessages, displayedRun, emptyFinal, finalText, presence, referencesIn, resultState } from "../chat/transcript";
import "./transcript.css";

const TABS = [
  ["chat", "chat", "协作"],
  ["versions", "box", "交付"],
  ["goals", "target", "目标"],
  ["knowledge", "book", "项目知识"],
  ["scene", "scene", "场景"],
] as const;

const CHAT_GROUPS_HIDE = new Set(["versions"]);

const AVATAR_TONES = ["a", "b", "c"] as const;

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
  // Desktop has no WebSocket presence feed. Do not project its empty stub as "offline".
  connected: boolean | null;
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

const EMPTY_MESSAGES: Message[] = [];
const EMPTY_RUNS: TaskRun[] = [];

function runLabel(status: TaskRun["status"], empty = false) {
  if (status === "completed" && empty) return "运行结束，待核对";
  return ({
    completed: "执行完成", failed: "执行失败", interrupted: "已中断", cancelled: "已停止",
    changes_requested: "需修改", awaiting_review: "待审阅", running: "运行中", queued: "排队中",
  })[status] ?? "状态未知";
}

function timeLabel(ts: number): string {
  return new Intl.DateTimeFormat("zh-CN", { hour: "2-digit", minute: "2-digit" }).format(ts);
}

function dayLabel(ts: number): string {
  const d = new Date(ts);
  return d.toLocaleDateString("zh-CN", { year: "numeric", month: "long", day: "numeric" });
}

function roleLabel(member: Member | undefined): string {
  if (!member) return "";
  if (member.kind === "user" && member.roleDescription === "owner") return "群主";
  return roleSummary(member.roleDescription) || member.adapter || "";
}

function PreviewDialog({ children, onClose, title, closeLabel }: {
  children: React.ReactNode;
  onClose: () => void;
  title: string;
  closeLabel: string;
}) {
  const titleId = useId();
  const ref = useRef<HTMLDialogElement | null>(null);
  useLayoutEffect(() => {
    const node = ref.current;
    const opener = document.activeElement;
    if (node && !node.open) node.showModal();
    return () => {
      node?.close();
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true });
    };
  }, []);
  return (
    <dialog
      aria-labelledby={titleId}
      ref={ref}
      onCancel={(event) => { event.preventDefault(); onClose(); }}
      onClick={event => {
        if (event.target !== event.currentTarget) return;
        const rect = event.currentTarget.getBoundingClientRect();
        if (event.clientX < rect.left || event.clientX >= rect.right ||
            event.clientY < rect.top || event.clientY >= rect.bottom) onClose();
      }}
    >
      <div className="modalTop">
        <h2 id={titleId}>{title}</h2>
        <IconButton icon="close" label={closeLabel} onClick={onClose} />
      </div>
      {children}
    </dialog>
  );
}

export function PreviewWorkbench(props: PreviewWorkbenchProps) {
  const {
    current,
    onlineUserIds,
    goalBar,
    senderMemberId,
    isAdmin,
    onCreateGroup,
    onView,
    quote,
    onQuote,
    onSend,
    onMember,
    onReview,
    onCancelRun,
    onRefresh,
  } = props;

  const view = !isAdmin && ["observability", "agent-config"].includes(props.view) ? "chat" : props.view;
  const accountName = props.accountName || (isAdmin ? "管理员" : "群成员");
  const guide = useContext(DesktopGuide);
  const { light } = useTheme();
  const platform = view === "settings" || view === "observability";
  const collapsed = props.sidebar?.leftMode === "rail";
  const { phone, setPhone, noRight, setNoRight, drawer, open, close, rightTab, setRightTab, reveal, root, searchFocus } =
    useWorkbenchPanels(view, collapsed, props.sidebar?.toggleLeft);
  const composerRef = useRef<HTMLTextAreaElement | null>(null);
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);
  const [memberViewId, setMemberViewId] = useState<string | null>(null);
  const setMemberView = (member: Member | null) => setMemberViewId(member?.id ?? null);
  const [messageId, selectMessage] = useState<string | null>(null);
  const [runViewId, setRunViewId] = useState<string | null>(null);
  const setRunView = (run: TaskRun | null) => setRunViewId(run?.id ?? null);
  const [mentionOpen, setMentionOpen] = useState(false);
  const [commandsOpen, setCommandsOpen] = useState(false);
  const [nameOpen, setNameOpen] = useState(false);
  const [noticeOpen, setNoticeOpen] = useState(false);
  const [toast, setToast] = useState<{ text: string; show: boolean }>({ text: "", show: false });
  const toastTimer = useRef<number | null>(null);
  const showToast = (text: string) => {
    setToast({ text, show: true });
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast((prev) => ({ ...prev, show: false })), 3200);
  };
  useEffect(() => () => { if (toastTimer.current) window.clearTimeout(toastTimer.current); }, []);

  const group = current?.group ?? null;
  useEffect(() => {
    selectMessage(null);
    setRightTab("members");
    setRunViewId(null);
  }, [group?.id, setRightTab]);
  useEffect(() => {
    setMemberViewId(null);
    setNoticeOpen(false);
    setNameOpen(false);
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
  const messages = current?.messages ?? EMPTY_MESSAGES;
  const runs = current?.runs ?? EMPTY_RUNS;
  const isChatGroup = group?.groupKind === "chat";
  const { onRetryRun } = props;
  const isGuideGroup = guide && isChatGroup && group?.isSystem;
  const agents = activeMembers.filter(m => m.kind !== "user");
  const tone = (id: string) => AVATAR_TONES[agents.findIndex(m => m.id === id) % AVATAR_TONES.length] ?? "you";
  const people = activeMembers.filter(m => m.kind === "user");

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

  const last = myMessages.at(-1);
  const reading = useReadingPosition(view === "chat" ? group?.id : undefined, last?.id, last?.content, last?.senderMemberId === senderMemberId);
  const openMessage = (id: string) => {
    selectMessage(id);
    reveal("details");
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

  const showMembers = () => {
    if (!phone && window.innerWidth > 1020 && rightTab === "members" && !noRight) setNoRight(true);
    else reveal("members");
  };

  const byOutput = useMemo(() => new Map(runs.map(run => [run.outputMessageId, run])), [runs]);
  const runFor = (message: Message) => displayedRun(byOutput.get(message.id), message);
  const openedRun = runs.find(run => run.id === runViewId);
  const openedOutput = messages.find(message => message.id === openedRun?.outputMessageId);
  const runView = displayedRun(openedRun, openedOutput);
  const openedEmpty = emptyFinal(runView, openedOutput);
  const selectedMessage = messages.find(message => message.id === messageId &&
    !isRetiredCard(message, members.find(member => member.id === message.senderMemberId)));
  const selectedRun = selectedMessage && runFor(selectedMessage);
  const selectedEmpty = emptyFinal(selectedRun, selectedMessage);
  const activeRuns = runs.filter(run => (run.status === "running" || run.status === "queued") &&
    !messages.some(m => m.id === run.outputMessageId && resultState(m, run).failed));

  return (
    <div className={`pv-root${light ? " light" : ""}`}>
      {phone && <div className="previewExit"><button type="button" onClick={() => setPhone(false)}>退出手机预览</button></div>}
      <div ref={root} className={`app${phone ? " phone" : ""}${noRight || platform ? " noRight" : ""}`} id="app"
        data-groups={collapsed ? "collapsed" : "expanded"} style={props.sidebar?.rootStyle}>
        <WorkspaceNavigation {...props} view={view} account={accountName} group={group} open={drawer === "groups"}
          blocked={drawer === "context"} close={close} searchFocus={searchFocus} preview={() => setPhone(true)} />
        {drawer && <div className="drawerBackdrop" aria-hidden="true" onClick={close} />}
        <main inert={!!drawer}>
          <header className="header">
            <IconButton className="icon mobileOnly" icon="menu" label="打开群列表" onClick={() => open("groups")} />
            {platform ? <button type="button" className="backToGroup" onClick={() => onView("chat")}>
              <Icon name="back" />返回协作{group && <span>{group.name}</span>}
            </button> : <>
              <div className="projectIcon">{group
                ? <GroupAvatar group={group} fallback={<Icon name={isChatGroup ? "chat" : "folder"} size={21} />} />
                : <Icon name="workspace" />}</div>
              <div className="group-title">
                <h1 title={group?.name}>{group
                  ? <button type="button" className="currentGroupName" aria-haspopup="dialog" aria-label={"查看完整群名 " + group.name}
                      onClick={() => setNameOpen(true)}><span>{group.name}</span></button>
                  : "未选择群"}</h1>
                {group && <p title={isAdmin ? group.workspacePath : undefined}>
                  {isGuideGroup ? "引导群 · 未绑定工作目录" : isChatGroup ? "聊天群" :
                    isAdmin && group.workspacePath ? group.workspacePath : "项目群"}
                </p>}
              </div>
              <div className="headRight">
                <IconButton className="icon" icon="notice" label="群公告" disabled={!group} onClick={() => setNoticeOpen(true)} />
                <button type="button" className="membersBtn" aria-label="群成员" title="群成员与任务队列" onClick={showMembers}>
                  <Icon name="users" size={17} /><span>{activeMembers.length} 位成员</span>
                </button>
                {!isGuideGroup && <IconButton className="icon" icon="more" label="群设置" disabled={!group} onClick={() => setNoticeOpen(true)} />}
              </div>
            </>}
          </header>

          {!platform && !props.emptyHome && <nav className="tabs" id="tabs" aria-label="群工作区">
            {TABS.filter(([id]) => id === "knowledge" ? props.knowledgePage : id === "goals" ? props.goalLabel : !(isChatGroup && CHAT_GROUPS_HIDE.has(id))).map(([id, icon, label]) => (
              <button type="button" key={id} aria-label={id === "knowledge" ? label : undefined}
                aria-current={view === id ? "page" : undefined} className={view === id ? "active" : ""} onClick={() => onView(id)}>
                <Icon name={icon} size={16} />{id === "goals" ? props.goalLabel : label}
              </button>
            ))}
          </nav>}

          <div id="content">
            {view !== "chat" && executing?.warningId && queuePanel}
            {props.emptyHome && view !== "settings" ? props.emptyHome : view === "chat" ? (
              <>
                {isGuideGroup && isAdmin && <GuideNextStep members={activeMembers} adminId={group?.adminMemberId}
                  allowDraft={!draft && !quote && !sending} fill={value => setDraft(prev => prev || value)}
                  onCreate={onCreateGroup} />}
                {!isChatGroup && goalBar && (goalBar.total > 0 || goalBar.versionName !== "暂无活动版本") && (
                  <div className="summary">
                    <Icon name="box" size={16} />
                    <strong title={goalBar.versionName}>{goalBar.versionName}</strong>
                    <span>{goalBar.total ? `Wave ${goalBar.done} / ${goalBar.total}` : "尚无 Wave"}</span>
                    {goalBar.total > 0 && <progress aria-label="Wave 完成进度" max={goalBar.total} value={goalBar.done} />}
                    <button type="button" onClick={() => onView("versions")}>查看交付<Icon name="right" size={14} /></button>
                  </div>
                )}
                {props.pendingGoalChange && props.goalStrip}
                {queuePanel}
                <div className="transcript" ref={reading.node} onScroll={reading.onScroll} aria-label="群消息" role="region" tabIndex={0}>
                  {myMessages.map((message, index) => {
                    const newDay = !index || new Date(myMessages[index - 1].createdAt).toDateString() !== new Date(message.createdAt).toDateString();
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
                    const avatarTone = tone(message.senderMemberId);
                    const decision = current?.reworks?.[run?.id ?? message.parentRunId ?? ""]?.decision;
                    const reply = !group?.archived && !decision && !streaming ? quoteForMessage(message, sender) : null;
                    const displayText = finalText(message.content);
                    const empty = run?.status === "completed" && !displayText.trim();
                    const reviewActions = reviewable && run?.reviewStatus === "pending" && canChangeRun(run) && <>
                      <button type="button" className="review-choice" onClick={() => onReview(run, "approved")}>✓ 通过审阅</button>
                      <button type="button" className="review-choice" onClick={() => onReview(run, "rejected")}>↺ 要求修改</button>
                    </>;
                    const references = streaming ? [] : referencesIn(displayText);
                    const disclosure = !streaming && displayText.length > 1000 ? reading.reply(message.id) : null;
                    return (
                      <Fragment key={message.id}>
                      {newDay && <div className="dateLine">{dayLabel(message.createdAt)}</div>}
                      <article className={`message${own ? " user" : ""}`}>
                        <div className={`avatar ${avatarTone}`} aria-hidden="true"><ProfileAvatar member={sender} /></div>
                        <div className="messageBody">
                          <div className="messageMeta">
                            <strong title={roleLabel(sender)}><ProfileName member={sender} /></strong>
                            {sender?.adapter && <span className="tag">{sender.adapter}</span>}
                            <time>{timeLabel(message.createdAt)}</time>
                            <button type="button" className="messageDetail" aria-label="查看消息详情"
                              onClick={() => openMessage(message.id)}><Icon name="more" size={16} /></button>
                          </div>
                          <div
                            className="bubble"
                            onClick={event => {
                              if ((event.target as Element).closest("a,button,summary,pre,code") || window.getSelection()?.toString()) return;
                              openMessage(message.id);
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
                            {displayText.trim() ? (disclosure ?
                              <details className="longReply" {...disclosure}>
                                <summary>
                                  {!disclosure.open && <span className="replyExcerpt">{markdownExcerpt(displayText)}</span>}
                                  <span className="replyToggle">
                                    <Icon name="right" size={15} />{disclosure.open ? "收起原文" : "展开完整原文"}
                                  </span>
                                </summary>
                                {disclosure.open && <MarkdownBlock text={displayText} members={members} />}
                              </details> : <MarkdownBlock text={displayText} members={members} />)
                              : streaming ? "正在等待输出…" : !failed && <p className="noOutput">
                                未提供正文。{run?.status === "completed" && "请核对交付结果中的文件和测试记录。"}
                              </p>}
                            <MessageReferences values={references} />
                            {failed && <div className="failureNotice" role="note">
                              <strong><Icon name="warning" size={16} />执行失败</strong>{run?.errorMessage?.trim() || "未提供失败原因"}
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
                                  <button type="button" className="showRun" onClick={() => setRunView(run)}>
                                    查看详情 ↗
                                  </button>
                                )}
                              </div>
                            )}
                            {!streaming && !failed && run && (
                              <div className="runLine" data-state={empty ? "empty" : run.status}>
                                <span className="dot" />
                                <span>{runLabel(run.status, empty)}</span>
                                {reviewable && run.reviewStatus && (run.reviewStatus !== "approved" || !!displayText.trim()) && (
                                  <span className="reviewState">
                                    {run.reviewStatus === "approved"
                                      ? "✓ 已审阅"
                                      : run.reviewStatus === "pending" ? "等待审阅" : "需修改"}
                                  </span>
                                )}
                              </div>
                            )}
                          </div>
                          {!decision && !streaming && message.parentRunId && (
                            <AppendedInstructions entries={current?.queue?.appendHistory?.[message.parentRunId]} />
                          )}
                          {!decision && <MessageCards message={message} members={members} state={current} />}
                          <div className="resultActions">
                          {run && current && <RunResult run={run} scope={current} onOpenRun={setRunView} empty={empty} />}
                          {onRetryRun && isChatGroup && !decision && !own && !streaming && run?.status === "interrupted" && canChangeRun(run) && (
                            <InterruptedChatRetry key={run.id} onRetry={() => onRetryRun(run)} />
                          )}
                          {!decision && !own && !streaming && (
                            <div className="messageTools">
                              {reviewActions && !displayText.trim()
                                ? <details className="manualReview"><summary>核对交付后审阅</summary>{reviewActions}</details>
                                : reviewActions}
                              {reply && (
                                <button type="button" className="chat-reply" onClick={() => {
                                  onQuote(reply);
                                  composerRef.current?.focus();
                                }}><Icon name="reply" size={15} />引用回复</button>
                              )}
                              {displayText.trim() && <button type="button" onClick={async () => {
                                try { await navigator.clipboard.writeText(displayText); showToast("已复制消息内容"); }
                                catch { showToast("复制失败，请手动选择原文"); }
                              }}><Icon name="copy" size={14} />复制原文</button>}
                            </div>
                          )}
                          </div>
                        </div>
                      </article>
                      </Fragment>
                    );
                  })}
                  {!group?.archived && messages.length === 0 && (
                    <div className="empty">
                      <h3>{isChatGroup ? "今天有什么新想法？" : "发布第一个任务"}</h3>
                      <p>{isChatGroup ? "在这里和你的 Agent 同事轻松聊聊。" : "在下方 @ 一位 Agent，开始协作。"}</p>
                    </div>
                  )}
                </div>
                {reading.unread && <button className="newMessages" type="button" onClick={reading.latest}>
                  <Icon name="down" size={16} />有新消息，回到底部
                </button>}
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
                      <button type="button" title="提及成员" aria-label="提及成员" disabled={!group} onClick={() => setMentionOpen(true)}>@</button>
                      <button type="button" title="命令菜单" aria-label="命令菜单" onClick={() => setCommandsOpen(true)}>/</button>
                      <CollaborationHelp />
                      <small>默认响应：{members.find(a => a.id === group?.adminMemberId && dispatchableMember(a))?.displayName ?? "未设置"}</small>
                      <button type="button" className="send" disabled={!group || sending || !draft.trim()} onClick={() => void send()}>
                        {sending ? "发送中" : "发送"}<Icon name="up" size={16} />
                      </button>
                    </div>
                  </div>
                  <div className="composerFoot">
                    <span>{sendKeyHint(props.sendKeyMode ?? "enter")}</span>
                    <span>切换群组会清空草稿</span>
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

        {!platform && <aside className={`inspector${drawer === "context" ? " open" : ""}`}
          inert={drawer === "groups"} role={drawer === "context" ? "dialog" : undefined}
          aria-modal={drawer === "context" || undefined} aria-label="群信息">
          <div className="rightTabs">
            <button type="button" aria-pressed={rightTab === "members"} className={rightTab === "members" ? "active" : ""} onClick={() => setRightTab("members")}>成员 <small>{activeMembers.length}</small></button>
            <button type="button" aria-pressed={rightTab === "queue"} className={rightTab === "queue" ? "active" : ""} onClick={() => setRightTab("queue")}>{group?.archived ? "历史" : "队列"} <small>{group?.archived ? runs.length : activeRuns.length}</small></button>
            <button type="button" aria-pressed={rightTab === "details"} className={rightTab === "details" ? "active" : ""} onClick={() => setRightTab("details")}>详情</button>
            <IconButton icon="close" label="关闭群信息" onClick={() => drawer ? close() : setNoRight(true)} />
          </div>
          <div id="rightContent">
            {rightTab === "members" && (
              <>
                {props.leaveControl}
                <div className="eyebrow">Agent <span>{agents.length} 位</span></div>
                {agents.map(agent => {
                  const active = activeRuns.find((run) => run.agentMemberId === agent.id);
                  return (
                    <button type="button" key={agent.id} className="memberRow" onClick={() => { setMemberView(agent); onMember(agent); }}>
                      <div className={`avatar ${tone(agent.id)}`}><ProfileAvatar member={agent} /></div>
                      <div className="memberInfo">
                        <strong>{agent.displayName}</strong>
                        {agent.id === group?.adminMemberId && <span className="tag">管理员</span>}
                        <small title={agent.roleDescription}>{roleLabel(agent)}</small>
                        <div className={`memberStatus${active ? "" : " idle"}`}>
                          {agent.runtimeStatus === "retiring" ? "待移除 · 当前任务继续执行" :
                            unsupportedWorker(agent) ? "接入已停用" : blockedRuntime(agent) ? blockedRuntime(agent)?.label :
                            active ? (active.status === "queued" ? "排队中" : "正在执行任务") :
                              agent.runtimeStatus === "ready" ? "空闲" : "待检测"}
                        </div>
                        <span className="memberMore">详情<Icon name="right" size={14} /></span>
                      </div>
                    </button>
                  );
                })}
                {props.invitationControl}
                <div className="eyebrow">群成员 <span>{people.length} 位</span></div>
                {people.map((person, index) => {
                  const state = presence(person, onlineUserIds);
                  return (
                    <button type="button" key={person.id} className="memberRow" data-online={state === "在线" && !blockedRuntime(person) && person.runtimeStatus !== "retiring"} onClick={() => { setMemberView(person); onMember(person); }}>
                      <div className={`avatar ${index === 0 ? "you" : ""}`}><ProfileAvatar member={person} /></div>
                      <div className="memberInfo">
                        <strong><ProfileName member={person} /></strong>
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
                <div className="eyebrow">当前群任务</div>
                {activeRuns.length === 0 && <div className="empty">当前没有排队或运行中的任务</div>}
                {activeRuns.map((run) => {
                  const agent = members.find((m) => m.id === run.agentMemberId);
                  return (
                    <div key={run.id} className="rightCard" style={{ margin: "0 0 13px" }}>
                      <div className="panelHead" style={{ marginBottom: 8 }}>
                        <h4>{agent?.displayName ?? "Agent"}</h4>
                        <span className={`tag ${run.status === "running" ? "blue" : ""}`}>{run.status === "running" ? "运行中" : "排队中"}</span>
                      </div>
                      {run.phase && <p>{PHASE_LABEL[run.phase] ?? run.phase}</p>}
                      <button type="button" className="secondary" style={{ marginTop: 13 }} onClick={() => setRunView(run)}>执行详情 ↗</button>
                    </div>
                  );
                })}
              </>
            ))}
            {rightTab === "details" && (
              <>
                <div className="eyebrow">消息详情</div>
                {selectedMessage ? (
                  <>
                    <div className="rightCard">
                      <div className="panelHead" style={{ marginBottom: 8 }}>
                        <h4>{members.find((m) => m.id === selectedMessage.senderMemberId)?.displayName ?? "已移除成员"}</h4>
                        <small className="muted">{timeLabel(selectedMessage.createdAt)}</small>
                      </div>
                      <p>{finalText(selectedMessage.content).trim().slice(0, 160)
                          || selectedRun?.errorMessage || "未提供正文"}</p>
                      <footer>
                        <span>{selectedRun ? runLabel(selectedRun.status, selectedEmpty) : resultState(selectedMessage).failed ? "发送失败" : "消息记录"}</span>
                        <button type="button" className="clearSelection" onClick={() => { selectMessage(null); }}>清除选择</button>
                      </footer>
                    </div>
                    {selectedRun && (
                      <div className="rightCard">
                        <h4>关联运行</h4>
                        <p>状态：{runLabel(selectedRun.status, selectedEmpty)}<br />阶段：{selectedRun.phase ? PHASE_LABEL[selectedRun.phase] ?? selectedRun.phase : "未上报"}</p>
                        {current && <RunResult run={selectedRun} empty={selectedEmpty} scope={current} onOpenRun={setRunView} detail />}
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
        </aside>}
      </div>

      {mentionOpen && (
        <PreviewDialog title="提及成员" closeLabel="关闭提及成员" onClose={() => setMentionOpen(false)}>
          <p>{activeMembers.some(m => m.kind !== "user" && dispatchableMember(m)) ? "选择一位 Agent 加入当前任务。" : "当前没有可用的 Agent，请联系管理员检查环境。"}</p>
          <div className="buttonRow">
            {activeMembers.filter(m => m.kind !== "user" && dispatchableMember(m)).map((agent) => (
              <button type="button" key={agent.id} className="secondary" onClick={() => { setDraft((prev) => `${prev}${/\S$/.test(prev) ? " " : ""}@${agent.displayName} `); setMentionOpen(false); requestAnimationFrame(() => composerRef.current?.focus()); }}>@{agent.displayName}</button>
            ))}
          </div>
        </PreviewDialog>
      )}
      {commandsOpen && (
        <PreviewDialog title="命令入口" closeLabel="关闭命令入口" onClose={() => setCommandsOpen(false)}>
          <p>选择要打开的页面。</p>
          <div className="buttonRow">
            {!isChatGroup && <button type="button" className="secondary" onClick={() => { onView("versions"); setCommandsOpen(false); }}>/ 交付</button>}
            {props.goalLabel && <button type="button" className="secondary" onClick={() => { onView("goals"); setCommandsOpen(false); }}>/ {props.goalLabel}</button>}
            {isAdmin && <button type="button" className="secondary" onClick={() => { onView("agent-config"); setCommandsOpen(false); }}>/ Agent 环境</button>}
          </div>
        </PreviewDialog>
      )}
      {runView && (
        <PreviewDialog title={`${members.find(m => m.id === runView.agentMemberId)?.displayName ?? "Agent"} · 执行详情`} closeLabel="关闭执行详情" onClose={() => setRunView(null)}>
          <span className={`tag ${runView.status === "running" ? "blue" : runView.status === "completed" && !openedEmpty ? "green" : "amber"}`}>{runLabel(runView.status, openedEmpty)}</span>
          <RunSummary run={runView} messages={myMessages} phase={runView.phase ? PHASE_LABEL[runView.phase] ?? runView.phase : undefined} />
          {current && <RunResult run={runView} empty={openedEmpty} scope={current} onOpenRun={setRunView} detail />}
          {["running", "queued"].includes(runView.status) && canChangeRun(runView) && (
            <button type="button" className="secondary" onClick={() => { onCancelRun(runView); setRunView(null); }}>取消运行</button>
          )}
        </PreviewDialog>
      )}
      {nameOpen && group && (
        <PreviewDialog title="当前群组" closeLabel="关闭群名" onClose={() => setNameOpen(false)}>
          <strong className="fullGroupName">{group.name}</strong>
          <p>{isGuideGroup ? "引导群" : isChatGroup ? "聊天群" : "项目群"} · {activeMembers.length} 位成员</p>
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
        <PreviewDialog title={`${memberView.displayName} · 成员详情`} closeLabel="关闭成员详情" onClose={() => setMemberView(null)}>
          <div className="buttonRow">
            <span className={`avatar ${tone(memberView.id)}`}><ProfileAvatar member={memberView} /></span>
            {memberView.runtimeStatus === "retiring"
              ? <span role="status" className="tag amber">待移除 · 当前任务继续执行</span>
              : unsupportedWorker(memberView) ? <span className="tag">接入已停用</span>
              : blockedRuntime(memberView) ? <span className="tag amber">{blockedRuntime(memberView)?.label}</span>
              : !memberView.isActive ? <span className="tag">已停用</span>
              : memberView.kind === "user" ? <span className="tag">{presence(memberView, onlineUserIds)}</span>
              : memberView.runtimeStatus === "ready" ? <span className="tag green">就绪</span>
              : <span className="tag amber">待检测</span>}
            <span className="tag">{memberView.kind === "agent" ? "Agent 同事" : memberView.kind === "chatbot" ? "ChatBot" : "人类成员"}</span>
          </div>
          <p className="worker-role">角色：{roleLabel(memberView) === "群主" ? "群主" : memberView.roleDescription || "—"}{memberView.id === group?.adminMemberId ? " · 群管理员 Agent" : ""}</p>
          {isAdmin && <label className="formLabel">工作区<input value={memberView.workspacePath || group?.workspacePath || ""} readOnly /></label>}
          {memberView.kind !== "user" && <label className="formLabel">适配器 / 模型<input value={`${memberView.adapter ?? "—"} · ${displayedModel(memberView.model) || "默认模型"}`} readOnly /></label>}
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
      <div id="toast" role="status" className={toast.show ? "show" : ""}>{toast.show && toast.text}</div>
    </div>
  );
}
