import { useEffect, useMemo, useRef, useState } from "react";
import { shouldSendOnKey } from "../../src/chat/sendKey";
import { createRoot } from "react-dom/client";
import { PageShell, PageSection } from "../../src/components/ui/PageLayout";
import { ButtonGroup, UiButton } from "../../src/components/ui/ButtonGroup";
import { Badge } from "../../src/components/ui/Badge";
import { Modal } from "../../src/components/ui/Modal";
import { advance, draftLimit, labels, parseDraft, projects, ready, roles, start, toggleMember, type Action, type Project, type Session } from "./session";
import "../../src/components/ui/ui.css";
import "../../src/design/preview.css";
import "./demo.css";

const tabs = ["群聊", "验收交付", "版本回放", "成员"] as const;
type Tab = typeof tabs[number];
const template = (p: Project) => "@阿码 @小验 " + p.goal;
const newRoom = (p: Project) => ({
  draft: template(p), message: "", reason: "", versions: [[] as Action[]],
});
function read(p: Project, events: Action[]) {
  return events.reduce((s, action) => advance(s, action, p), start(p));
}
function person(id: Session["order"][number]) {
  return roles.find(r => r.id === id)!;
}

function Transcript({ session }: { session: Session }) {
  const area = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (area.current) area.current.scrollTop = area.current.scrollHeight;
  }, [session.log.length]);
  return <div ref={area} className="transcript" role="log" aria-label="群消息">
    {session.log.map(({ actor, text }, index) => {
      const role = actor === "guide" || actor === "me" ? null : person(actor);
      const name = role?.displayName ?? (actor === "me" ? "你" : "引导助手");
      return <article key={index} className="message">
        <span className={"avatar " + (role?.tone ?? (actor === "me" ? "you" : ""))}>{name[0]}</span>
        <div className="messageBody">
          <div className="messageMeta"><b>{name}</b><small>{role ? role.job + " · 模拟" : actor === "me" ? "负责人" : "首个任务"}</small></div>
          <div className="bubble"><p>{text}</p></div>
        </div>
      </article>;
    })}
  </div>;
}

function Members({ session: s, pick, targets }: {
  session: Session; pick: (name: string) => void; targets: string[];
}) {
  const editing = s.phase === "draft" || s.phase === "returned";
  return <>
    <h3 className="eyebrow">模拟成员 · {editing ? "点击切换提及" : "本轮状态"}</h3>
    {roles.map(r => {
      const i = s.order.indexOf(r.id);
      const status = i < 0 ? "空闲" : i < s.completed ? "已完成" : i === s.completed ? "运行中" : "排队中";
      return <button key={r.id} className="memberRow" onClick={() => pick(r.displayName)}
        disabled={!editing} aria-pressed={editing ? targets.includes(r.id) : undefined}>
        <span className={"avatar " + r.tone}>{r.displayName[0]}</span>
        <span className="memberInfo"><b>{r.displayName}{editing && targets.includes(r.id) ? " ✓" : ""}</b><small>{r.job} · {r.id}</small></span>
        <Badge tone={status === "运行中" ? "accent" : "neutral"}>{status}</Badge>
      </button>;
    })}
    <div className="rightCard">
      <h4>RSI · 交付进度</h4>
      {["执行完成", "人工验收", "确认交付"].map((title, i) => {
        const complete = [
          s.completed > 0 && s.completed === s.order.length,
          s.phase === "accepted" || s.phase === "delivered",
          s.phase === "delivered",
        ][i];
        return <p key={title} className={complete ? "passed" : ""}>{complete ? "✓" : "○"}　{title}</p>;
      })}
    </div>
    <p className="hint">执行完成 ≠ 验收通过 ≠ 已交付。工作单来自固定示例，修改输入只改变派工与记录。</p>
  </>;
}

function download(p: Project, s: Session, version: number) {
  if (s.phase !== "delivered") return;
  const text = [
    "ohMyWorkPanel · 本地演示工作单（模拟数据）", p.name + " · v" + version,
    s.task, ...s.order.map(id => person(id).job + "：" + p[id]), "已人工验收 · 已确认交付",
  ].join("\n\n");
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([text], { type: "text/plain;charset=utf-8" }));
  link.download = "workpanel-demo-" + p.name + "-v" + version + ".txt";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}

function App() {
  const [rooms, setRooms] = useState(() => projects.map(newRoom));
  const [group, setGroup] = useState(0);
  const [tab, setTab] = useState<Tab>("群聊");
  const [light, setLight] = useState(false);
  const [reset, setReset] = useState(false);
  const [version, setVersion] = useState(0);
  const [cursor, setCursor] = useState(0);
  const [playing, setPlaying] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const room = rooms[group];
  const project = projects[group];
  const count = room.versions.length;
  const events = room.versions[count - 1];
  const s = useMemo(() => read(project, events), [project, events]);
  const replay = room.versions[version];
  const snapshot = useMemo(() => read(project, replay.slice(0, cursor)), [project, replay, cursor]);
  const reviewing = tab === "版本回放";
  const shown = reviewing ? snapshot : s;
  const canAssign = s.phase === "draft" || s.phase === "returned";
  const draftKey = canAssign ? "draft" : "message";
  const draft = room[draftKey];
  const { order: targets, error } = parseDraft(draft);
  const warning = error || (targets.length && !canAssign ? "当前工作单尚未处理完，请移除提及或先交付。" : "");
  const preview = targets.length ? "派工顺序 · " + targets.map(id => person(id).displayName).join(" → ")
    : draft.trim() ? "普通群消息 · 不会派工" : "点击成员派工，或直接输入普通消息";

  useEffect(() => {
    if (!playing) return;
    if (cursor >= replay.length) { setPlaying(false); return; }
    const timer = setTimeout(() => setCursor(cursor + 1), 1300);
    return () => clearTimeout(timer);
  }, [playing, cursor, replay.length]);

  function update(patch: Partial<typeof room>) {
    setRooms(rooms.map((item, i) => i === group ? { ...room, ...patch } : item));
  }
  function selectGroup(index: number) {
    setPlaying(false);
    setVersion(0);
    setCursor(0);
    setGroup(index);
    setTab("群聊");
  }
  function show(next: Tab) {
    setPlaying(false);
    if (next === "版本回放") {
      setVersion(count - 1);
      setCursor(events.length);
    }
    setTab(next);
  }
  function act(action: Action) {
    const result = advance(s, action, project);
    if (result === s) return;
    const patch: Partial<typeof room> = {
      versions: [...room.versions.slice(0, -1), [...events, action]],
    };
    if (action.type === "send") patch[draftKey] = "";
    if (action.type === "reject") {
      patch.draft = s.task + "\n修改意见：" + action.reason.trim();
      patch.reason = "";
      show("群聊");
    }
    update(patch);
  }
  function pick(name: string) {
    if (!canAssign || reviewing) return;
    update({ draft: toggleMember(draft, name) });
    show("群聊");
    requestAnimationFrame(() => input.current?.focus());
  }
  function nextVersion() {
    if (s.phase !== "delivered") return;
    update({ ...newRoom(project), draft: room.message.trim() ? room.message : template(project), versions: [...room.versions, []] });
    show("群聊");
  }
  const roster = <Members session={s} pick={pick} targets={targets} />;
  const stage = <div className="stage" role="status">
    <div><b>{labels[s.phase]}</b>
      <small>{s.phase === "running" ? s.order.map((id, i) =>
        person(id).displayName + (i < s.completed ? " ✓" : i === s.completed ? " 运行中" : " 排队中")).join(" → ")
        : canAssign ? (error ? "请先修正草稿" : preview) : "完成 ≠ 验收 ≠ 交付"}</small>
    </div>
    {s.phase === "running"
      ? <UiButton className="primary" onClick={() => act({ type: "step" })}>完成本步 →</UiButton>
      : canAssign
        ? tab === "群聊"
          ? draft.trim()
            ? <UiButton className="secondary" onClick={() => show("成员")}>选成员</UiButton>
            : <UiButton className="secondary" onClick={() => update({ draft: template(project) })}>恢复示例</UiButton>
          : <UiButton className="secondary" onClick={() => show("群聊")}>去派工</UiButton>
        : tab === "群聊" && <UiButton className="primary" onClick={() => show("验收交付")}>
          {s.phase === "done" ? "去验收" : s.phase === "accepted" ? "去交付" : "查看工作单"}</UiButton>}
  </div>;

  return <div className={"pv-root demo" + (light ? " light" : "")}>
    <div className="review" inert={reset}>
      {window.top === window.self && <a href="../">← 官网</a>}
      <strong>本地示例 · 无模型调用</strong>
      <div>
        <button onClick={() => setLight(!light)}>{light ? "深色" : "浅色"}</button>
        <button onClick={() => { setPlaying(false); setReset(true); }}>重置</button>
      </div>
    </div>
    <div className="app" inert={reset}>
      <nav className="rail" aria-label="工作台">
        <div className="logo">w<span>.</span></div>
        {tabs.map((t, i) => <button key={t} aria-label={t} title={t}
          className={"railItem" + (tab === t ? " selected" : "")} onClick={() => show(t)}>{["◫","✓","◷","◎"][i]}</button>)}
      </nav>
      <aside className="sidebar">
        <div className="brand">ohMyWorkPanel<span>WORKSPACE · DEMO</span></div>
        <div className="sideHeading">项目群</div>
        {projects.map((p, i) => <button key={p.name} className={"group" + (group === i ? " active" : "")}
          onClick={() => selectGroup(i)}>
          <span className="groupIcon">{p.icon}</span>
          <span>{p.name}<small>v{rooms[i].versions.length} · {labels[read(p, rooms[i].versions.at(-1)!).phase]}</small></span>
        </button>)}
        <div className="sidebarFooter">
          <div className="server">仅本页内存 · 刷新清空</div>
          <div className="profile"><span className="avatar you">你</span>项目负责人</div>
        </div>
      </aside>
      <main>
        <div className="header">
          <div className="projectIcon">{project.icon}</div>
          <h1>{project.name}<Badge>v{reviewing ? version + 1 : count}</Badge></h1>
          <select className="mobileOnly" aria-label="切换项目群" value={group} onChange={e => selectGroup(+e.target.value)}>
            {projects.map((p, i) => <option key={i} value={i}>{p.name}</option>)}
          </select>
          <span className="mobileOnly">v{reviewing ? version + 1 : count}</span>
          <div className="headRight"><Badge tone="accent">{labels[shown.phase]}</Badge></div>
        </div>
        <nav className="tabs" aria-label="项目视图">
          {tabs.map(t => <button key={t} className={tab === t ? "active" : ""} aria-current={tab === t ? "page" : undefined}
            onClick={() => show(t)}>{t}</button>)}
        </nav>
        <PageShell density="compact" id="content">
          {tab === "群聊" && <>
            {s.phase === "draft" && s.log.length === 1 && <div className="guide">
              <b>协作演示</b>
              <span>01　@ 派工</span><span>02　核对工作单</span><span>03　交付与回放</span>
            </div>}
            <Transcript session={s} />
            {stage}
            {s.phase !== "delivered" && <div className="composerWrap">
              <div className="composer">
                <textarea rows={2} ref={input} aria-label="群消息" value={draft} maxLength={draftLimit}
                  aria-invalid={!!warning} aria-describedby="draft-note"
                  placeholder={canAssign ? "@ 提及成员派工，或发送普通消息" : "发送普通消息"}
                  onChange={e => update({ [draftKey]: e.target.value })}
                  onKeyDown={e => {
                    if (!e.nativeEvent.isComposing && shouldSendOnKey("enter", e.key, e.shiftKey, e.ctrlKey, e.metaKey)) {
                      e.preventDefault();
                      act({ type: "send", text: draft });
                    }
                  }} />
                <div className="composerTools">
                  {canAssign && roles.map(r => <button key={r.id} aria-pressed={targets.includes(r.id)} onClick={() => pick(r.displayName)}>@{r.displayName}</button>)}
                  <UiButton className="send" disabled={!draft.trim() || !!warning}
                    onClick={() => act({ type: "send", text: draft })}>{targets.length ? "发送派工" : "发送消息"}</UiButton>
                </div>
              </div>
              <div id="draft-note" className="composerFoot" aria-live="polite">
                {warning ? <strong>{warning}</strong> : "固定示例回复 · 请勿输入敏感信息 · 刷新清空"}
              </div>
            </div>}
          </>}
          {tab === "成员" && <div className="pageScroll">{roster}</div>}
          {tab === "验收交付" && <div className="pageScroll" key={s.phase}>
            {stage}
            <PageSection title={"示例工作单 · v" + count} description={s.task || "请先在群聊中派工。"}>
              {s.attempt > 0 && <p className="hint">第 {s.attempt} 轮 · 逐项核对预设内容与派工要求。示例不执行代码或真实测试。</p>}
              {s.order.map((id, i) => <label className="item" key={id}>
                <input type="checkbox" checked={s.checked.includes(id)} disabled={s.phase !== "done"}
                  onChange={() => act({ type: "check", id })} />
                <span><b>{person(id).job} · {person(id).displayName}</b><br/>{i < s.completed ? project[id] : "等待执行"}</span>
              </label>)}
              {s.phase === "done" && <>
                <input aria-label="退回原因" maxLength={120} value={room.reason} onChange={e => update({ reason: e.target.value })} placeholder="需要修改？填写退回原因" />
                {room.reason.trim() && <p className="hint">已填写退回原因。如需通过验收，请先清空原因。</p>}
                <ButtonGroup>
                  <UiButton className="secondary" disabled={!room.reason.trim()} onClick={() => act({ type: "reject", reason: room.reason })}>退回修改</UiButton>
                  <UiButton className="primary" disabled={!ready(s) || !!room.reason.trim()} onClick={() => act({ type: "accept" })}>通过验收</UiButton>
                </ButtonGroup>
              </>}
              {s.phase === "accepted" && <ButtonGroup>
                <UiButton className="primary" onClick={() => act({ type: "deliver" })}>确认交付</UiButton>
              </ButtonGroup>}
              {s.phase === "delivered" && <ButtonGroup>
                <UiButton className="secondary" onClick={() => download(project, s, count)}>下载工作单</UiButton>
                <UiButton className="secondary" onClick={() => show("版本回放")}>回看过程</UiButton>
                <UiButton className="primary" onClick={nextVersion}>新建下一版</UiButton>
              </ButtonGroup>}
            </PageSection>
          </div>}
          {reviewing && <>
            <div className="playback">
              <select aria-label="回放版本" value={version} onChange={e => {
                setPlaying(false); setVersion(+e.target.value); setCursor(0);
              }}>
                {room.versions.map((v, i) => <option key={i} value={i}>v{i + 1} · {v.length} 步</option>)}
              </select>
              <button disabled={!cursor} onClick={() => { setPlaying(false); setCursor(cursor - 1); }}>上一步</button>
              <button disabled={!replay.length} className="primary" onClick={() => {
                if (cursor === replay.length) setCursor(0);
                setPlaying(!playing);
              }}>{playing ? "暂停" : "播放"}</button>
              <button disabled={cursor === replay.length} onClick={() => { setPlaying(false); setCursor(cursor + 1); }}>下一步</button>
              <input type="range" aria-label="回放进度" min={0} max={replay.length} value={cursor}
                onChange={e => { setPlaying(false); setCursor(+e.target.value); }} />
              <small>只读回放 · {cursor} / {replay.length} · {labels[snapshot.phase]}</small>
              {snapshot.phase === "delivered" && <UiButton className="secondary"
                onClick={() => download(project, snapshot, version + 1)}>下载 v{version + 1} 工作单</UiButton>}
            </div>
            <Transcript session={snapshot} />
          </>}
        </PageShell>
      </main>
      <aside className="inspector">
        <div id="rightContent">{reviewing ? <><h3>历史快照</h3><p>只读 · v{version + 1}</p><p>{snapshot.task}</p><p>{labels[snapshot.phase]}</p></> : roster}</div>
        <div className="rightFoot">Design 1105 · v2.2.0 界面参考</div>
      </aside>
    </div>
    {reset && <div onKeyDown={e => {
      if (e.key !== "Tab") return;
      const buttons = Array.from(e.currentTarget.querySelectorAll("button"));
      const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
      e.preventDefault();
      const next = index < 0 && e.shiftKey ? buttons.length - 1 : index + (e.shiftKey ? -1 : 1);
      buttons[(next + buttons.length) % buttons.length].focus();
    }}><Modal title="清空所有演示记录？" onClose={() => setReset(false)}>
      <p>所有群的消息、工作单和版本将清空。</p>
      <ButtonGroup>
        <UiButton className="secondary" onClick={() => setReset(false)}>取消</UiButton>
        <UiButton className="primary" onClick={() => { setRooms(projects.map(newRoom)); selectGroup(0); setReset(false); }}>确认重置</UiButton>
      </ButtonGroup>
    </Modal></div>}
  </div>;
}

createRoot(document.getElementById("root")!).render(<App />);
