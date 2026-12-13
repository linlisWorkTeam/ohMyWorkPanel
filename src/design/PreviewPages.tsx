//! 参考站各领域页面（1:1 结构，真实数据）。
//!
//! 所有类名来自 `.local-dev/ref/style.css`；无数据的区块按参考站空态降级。

import { RoomEditor, type RoomAccess } from "../scene/RoomEditor";
import { PixelScene } from "../scene/PixelScene";
import { roomDraft, seated } from "../scene/room";
import { SceneDesk } from "../scene/SceneDesk";
import { SceneFlow } from "../scene/SceneFlow";
import { sceneActivity } from "../scene/activity";
import { sceneLabels, summarizeScene } from "../scene/sceneModel";
import { ProfileAvatar } from "../accounts/MemberProfile";
import { displayedModel } from "../members/modelChoice";
import { unsupportedWorker, availableMember, blockedRuntime, canDetectMember } from "../members/memberForm";
import { useCallback, useEffect, useRef, useState } from "react";

import { api, requiresAuth } from "../api";
import { AccountSettings } from "../accounts/AccountSettings";
import { VersionView } from "../workflow/VersionView";
import type { GoalBarState } from "../hooks/useGoalBar";
import type {
  ExtensionStatus, Group, GroupState, LogEntry, Member, RuntimeSettings, TaskRun,
} from "../types";

export type PreviewPageProps = {
  isAdmin: boolean;
  group: Group | null;
  members: Member[];
  runs: TaskRun[];
  onlineUserIds: ReadonlySet<string> | null;
  senderMemberId: string | null;
  goalBar: GoalBarState | null;
  light: boolean;
  onToggleLight: () => void;
  onView: (view: string) => void;
  onMember: (member: Member) => void;
  onRefresh: () => Promise<void> | void;
};

function errText(reason: unknown): string {
  if (reason instanceof Error) return reason.message;
  return String(reason);
}

function Heading({ over, title, sub, action }: { over: string; title: string; sub: string; action?: React.ReactNode }) {
  return (
    <div className="pageHeading">
      <div>
        <div className="overline">{over}</div>
        <h2>{title}</h2>
        <p>{sub}</p>
      </div>
      {action}
    </div>
  );
}

function Stats({ items }: { items: Array<[string, string, string]> }) {
  return (
    <div className="cards">
      {items.map(([label, value, unit]) => (
        <div className="stat" key={label}>
          <span>{label}</span>
          <strong>{value}<small>{unit}</small></strong>
        </div>
      ))}
    </div>
  );
}

function PageError({ message }: { message: string }) {
  return <div className="panel"><p className="small" style={{ color: "var(--red)" }}>{message}</p></div>;
}

/* ---------------------------------------------------------------- 交付 */

export function DeliveryPage({ group, members, senderMemberId, onView }: PreviewPageProps) {
  const [error, setError] = useState<string | null>(null);
  if (!group) return null;
  return (
    <div className="pageScroll">
      <Heading over="DELIVERY" title="项目交付" sub="按版本查看需求、Wave 和发布记录。" />
      {error && <PageError message={error} />}
      <VersionView group={group} members={members} senderMemberId={senderMemberId}
        onError={setError} onGotoChat={() => onView("chat")} />
    </div>
  );
}

/* ---------------------------------------------------------------- 场景 */

export function ScenePage(props: Pick<PreviewPageProps, "onMember" | "onView" | "onlineUserIds"> & RoomAccess & { state: GroupState; actions?: import("../scene/desk").SceneActions }) {
  const { onMember, onView, state } = props;
  const [selected, select] = useState<string | null>(null);
  const openActor = (agent: Member) => props.actions ? select(agent.id) : onMember(agent);
  const { runs, group } = state;
  const members = state.members.filter(m => m.groupId === group.id && m.isActive);
  const people = members.filter(m => m.kind === "user");
  const byId = new Map(members.map(m => [m.id, m]));
  const raw = sceneActivity(group.id, members, runs, state.queue);
  const activity = seated(raw, roomDraft(raw, state.scene));
  const summary = summarizeScene(activity);
  const reviews = runs.filter(run => run.groupId === group.id && run.reviewStatus === "pending");

  return (
    <div className="pageScroll">
      <Heading
        over="AGENT PLAYGROUND"
        title="大家都在忙什么"
        sub="每个群一个房间，场景只是协作状态的另一种表达。"
        action={<button type="button" className="secondary" onClick={() => onView("chat")}>返回协作 ↗</button>}
      />
      <Stats items={[
        ["在场 Agent", String(summary.total), "位"],
        ["正在工作", String(summary.working + summary.thinking), "位"],
        ["等待审批", String(reviews.length), "项"],
      ]} />
      <RoomEditor state={state} agents={raw} viewerId={props.viewerId} onRefresh={props.onRefresh} />
      <SceneDesk state={state} actions={props.actions} selected={selected} select={select} onProfile={onMember} />
      <SceneFlow state={state} />
      {state.scene && <div className="room-preview">
        <PixelScene room={state.scene} agents={activity} onSelectAgent={id => {
          const actor = byId.get(id);
          if (actor) openActor(actor);
        }} />
      </div>}
      <div className="scene">
        <div className="zone" role="group" aria-label="成员执行状态">
          <h4>WORK ZONE / 工位区</h4>
          {activity.map(({ id, state }, index) => {
            const agent = byId.get(id);
            if (!agent) return null;
            const availability = agent.runtimeStatus === "retiring" ? "待移除" : blockedRuntime(agent)?.label;
            return (
              <button type="button" key={id} className="pixel" data-state={state} onClick={() => openActor(agent)}>
                {!props.state.scene && <div className={`pixelPerson tone-${["a", "b", "c", "d"][index % 4]}`} />}
                <small>{agent.displayName} · {sceneLabels[state]}{availability && ` · ${availability}`}</small>
              </button>
            );
          })}
          {activity.length === 0 && <p className="small muted">还没有 Agent 成员。</p>}
        </div>
        <div className="zone">
          <h4>MEETING / 交流区</h4>
          {people.map((person) => (
            <button type="button" key={person.id} className="pixel" onClick={() => onMember(person)}>
              <div className="pixelPerson tone-d" />
              <small>{person.displayName} · {person.authUserId && props.onlineUserIds?.has(person.authUserId) ? "在线" : "群成员"}</small>
            </button>
          ))}
        </div>
      </div>
      <p className="small muted" style={{ marginTop: 18 }}>↗ 点击角色查看当前任务和成员资料。</p>
    </div>
  );
}

/* ---------------------------------------------------------------- 扩展 */

export function ExtensionsPage(props: PreviewPageProps) {
  const { group, onRefresh } = props;
  const [extensions, setExtensions] = useState<ExtensionStatus[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    if (!group) return;
    try {
      setExtensions(await api.listGroupExtensions(group.id));
      setError(null);
    } catch (reason) {
      setError(errText(reason));
    }
  }, [group?.id]);

  useEffect(() => { void load(); }, [load]);

  return (
    <div className="pageScroll">
      <Heading over="EXTENSIONS" title="连接更多可能" sub="扩展按群启用，始终保持在工作台上下文中。" />
      {error && <PageError message={error} />}
      {extensions.map((ext) => (
        <div className="panel" key={ext.id}>
          <div className="panelHead">
            <h3>◉ {ext.name} <span className="tag">{ext.version}</span></h3>
            <label className="pillSwitch">
              <input
                type="checkbox"
                checked={ext.enabled}
                disabled={busy}
                onChange={(e) => {
                  setBusy(true);
                  void api.setExtensionEnabled(group?.id ?? "", ext.id, e.target.checked)
                    .then(() => { void load(); void onRefresh(); })
                    .catch((reason) => setError(errText(reason)))
                    .finally(() => setBusy(false));
                }}
              />启用
            </label>
          </div>
          <p className="small muted">{ext.healthDetail || "扩展运行空间。"} {ext.healthy ? "" : "（当前不可用）"}</p>
          <button type="button" className="secondary" disabled={!ext.enabled}>打开扩展 ↗</button>
        </div>
      ))}
      {extensions.length === 0 && <div className="panel"><p className="small muted">当前群还没有可用扩展。</p></div>}
    </div>
  );
}

/* ---------------------------------------------------------------- Agent 环境 */

export function AgentsPage(props: PreviewPageProps) {
  const { members, onMember, onRefresh } = props;
  const agents = members.filter((m) => m.isActive && m.kind === "agent");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const scan = useRef(0);
  useEffect(() => () => { ++scan.current; }, [props.group?.id, props.group?.archived, props.isAdmin, agents.filter(canDetectMember).map(m => m.id).join(",")]);
  const detectAll = async () => {
    if (!props.isAdmin || props.group?.archived) return;
    setBusy(true);
    try {
      const revision = scan.current;
      for (const agent of agents.filter(canDetectMember)) {
        if (revision !== scan.current) return;
        await api.detectAgent(agent.id).catch(() => undefined);
      }
      if (revision === scan.current) await onRefresh();
    } catch (reason) {
      setError(errText(reason));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="pageScroll">
      <Heading
        over="AGENT ENVIRONMENT"
        title="你的 Agent 同事"
        sub={requiresAuth ? "仅检查服务器运行环境和配置，不代表已登录。" : "适配器、模型与工作环境，在一处管理。"}
        action={props.isAdmin && !props.group?.archived && <button type="button" className="primary" disabled={busy || !agents.some(canDetectMember)} onClick={() => void detectAll()}>↻ 检测环境</button>}
      />
      {error && <PageError message={error} />}
      <div className="configGrid">
        {agents.map((agent, index) => (
          <div className="panel" key={agent.id}>
            <div className="panelHead">
              <div className={`avatar ${["a", "b", "c", ""][index % 4]}`}><ProfileAvatar member={agent} /></div>
              {unsupportedWorker(agent) ? <span className="tag">接入已停用</span> :
                <span className={`tag ${agent.runtimeStatus === "ready" ? "green" : "amber"}`}>{agent.runtimeStatus === "ready" ? "就绪" : agent.runtimeStatus === "retiring" ? "待移除" : blockedRuntime(agent)?.label ?? "待检测"}</span>}
            </div>
            <h3 style={{ margin: 0 }}>{agent.displayName} <span className="tag">{agent.adapter ?? "未配置"}</span></h3>
            <p className="muted small">{agent.roleDescription || "—"}<br />{displayedModel(agent.model) || "默认模型"}</p>
            <button type="button" className="secondary" onClick={() => onMember(agent)}>{props.group?.archived || !availableMember(agent) ? "查看详情" : "配置与详情 ↗"}</button>
          </div>
        ))}
        {agents.length === 0 && <div className="panel"><p className="small muted">还没有 Agent 成员。</p></div>}
      </div>
    </div>
  );
}

/* ---------------------------------------------------------------- 可观测 */

export function LogsPage({ runs }: PreviewPageProps) {
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [filter, setFilter] = useState("所有级别");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      setLogs(await api.listLogs({ limit: 40 }));
      setError(null);
    } catch (reason) {
      setError(errText(reason));
    }
  }, []);

  useEffect(() => { void load(); }, [load]);

  const active = runs.filter((run) => run.status === "running" || run.status === "queued").length;
  const errors = logs.filter((log) => log.level === "error").length;
  const shown = logs.filter((log) => filter === "所有级别" || log.level.toUpperCase() === filter);

  return (
    <div className="pageScroll">
      <Heading
        over="OBSERVABILITY"
        title="运行的每一步，都可追溯"
        sub="平台日志覆盖所有群，仅平台管理员可查看。"
        action={<button type="button" className="secondary" disabled={busy} onClick={() => { setBusy(true); void load().finally(() => setBusy(false)); }}>↻ 刷新日志</button>}
      />
      <Stats items={[["服务状态", "正常", "运行中"], ["活动任务", String(active), "项"], ["最新错误", String(errors), "条"]]} />
      {error && <PageError message={error} />}
      <div className="panel">
        <div className="panelHead">
          <h3>最近日志</h3>
          <select style={{ width: 110, fontSize: 10, padding: 5 }} value={filter} onChange={(e) => setFilter(e.target.value)}>
            <option>所有级别</option><option>INFO</option><option>WARN</option><option>ERROR</option>
          </select>
        </div>
        {shown.map((log) => (
          <div className="log" key={log.id}>
            <span style={{ color: "var(--faint)" }}>{new Date(log.createdAt).toLocaleTimeString("zh-CN", { hour12: false })}</span>{" "}
            <span style={{ color: log.level === "error" ? "var(--red)" : log.level === "warn" ? "var(--amber)" : "var(--green)" }}>{log.level.toUpperCase()}</span>{" "}
            <span>{log.source}</span><br />
            <span style={{ color: "var(--dim)", paddingLeft: 64 }}>{log.message}{log.details ? ` · ${log.details}` : ""}</span>
          </div>
        ))}
        {shown.length === 0 && <p className="small muted">没有匹配的日志。</p>}
      </div>
    </div>
  );
}

/* ---------------------------------------------------------------- 设置 */

export function SettingsPage(props: PreviewPageProps) {
  const { light, onToggleLight } = props;
  const [settings, setSettings] = useState<RuntimeSettings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    if (!props.isAdmin) return;
    void api.getSettings().then(setSettings).catch((reason) => setError(errText(reason)));
  }, [props.isAdmin]);

  return (
    <div className="pageScroll">
      <Heading over="PREFERENCES" title="让工作台适合你" sub="外观与输入偏好，不打断正在进行的协作。" />
      <AccountSettings isAdmin={props.isAdmin} />
      {error && <PageError message={error} />}
      <div className="panel">
        <div className="panelHead"><h3>外观主题</h3><span className="tag">设计 1105</span></div>
        <div className="buttonRow">
          <button type="button" className={light ? "secondary" : "primary"} onClick={() => { if (light) onToggleLight(); }}>● Graphite · 深色</button>
          <button type="button" className={light ? "primary" : "secondary"} onClick={() => { if (!light) onToggleLight(); }}>○ Atlas · 浅色</button>
        </div>
        <p className="muted small">当前发布保留深浅两种视觉方向；旧七套主题在旧壳中仍可用。</p>
      </div>
      {props.isAdmin && <div className="panel">
        <h3>运行时偏好</h3>
        <label className="formLabel">心跳间隔（秒）
          <input
            type="number"
            min={1}
            value={settings?.heartbeatFocusSeconds ?? 15}
            onChange={(e) => setSettings((prev) => prev ? { ...prev, heartbeatFocusSeconds: Number(e.target.value) || 1 } : prev)}
          />
        </label>
        <label className="pillSwitch"><input type="checkbox" checked={settings?.heartbeatAuto ?? true} onChange={(e) => setSettings((prev) => prev ? { ...prev, heartbeatAuto: e.target.checked } : prev)} />自动心跳</label>
        <div className="buttonRow" style={{ marginTop: 20 }}>
          <button type="button" className="primary" disabled={!settings} onClick={() => {
            if (!settings || !props.isAdmin) return;
            setSaved(false);
            void api.updateSettings(settings).then((next) => { setSettings(next); setSaved(true); }).catch((reason) => setError(errText(reason)));
          }}>保存设置</button>
          {saved && <span className="small muted">已保存</span>}
        </div>
      </div>}
      <div className="panel">
        <h3>关于此设计</h3>
        <p className="small muted">UI / UX Design 01 · 2026.11<br />群即工作空间 · Agent 是同事 · 人在关键节点拍板</p>
      </div>
    </div>
  );
}
