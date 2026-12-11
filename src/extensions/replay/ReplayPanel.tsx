import { Fragment, useEffect, useMemo, useRef, useState, type ChangeEvent } from "react";
import { PHASE_LABEL } from "../../components/uiShared";
import { PageHeader, PageShell, UiButton } from "../../components/ui";
import { projectContentForList } from "../../chat/messageContent";
import { PreviewMessage, dayLabel } from "../../design/PreviewMessage";
import "../../design/preview.css";
import { RunDetails } from "../../members/RunDetails";
import { ChatTranscript } from "../../shell/ChatTranscript";
import { THEMES, type ThemeId } from "../../theme";
import type { Member, TaskRun } from "../../types";
import { validateReplay, type ReplayData } from "./format";
import { createReplayProjector, labelStep, makeTimeline, recordedParts, replayDelays } from "./timeline";
import "./replay.css";
import sample from "./standalone/rsi.wpreplay.json";

const MAX_FILE = 128 * 1024 * 1024;
const PAGE = 80;

type Props = {
  initial?: ReplayData;
  onTheme: (theme: ThemeId) => void;
  theme: ThemeId;
  initialLayout?: "workbench" | "classic";
  initialLight?: boolean;
};

function formatDate(at: number) {
  return new Date(at).toLocaleString("zh-CN", {
    month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit",
  });
}

// Take only what the shared presenter needs. Do not create a live Group or Agent.
function replayMembers(data: ReplayData): Member[] {
  return data.members.map((m) => ({
    id: m.id, kind: m.kind, displayName: m.displayName,
    avatarColor: CSS.supports("color", m.avatarColor) ? m.avatarColor : "var(--lp-text-tertiary)",
    groupId: data.group.id, roleDescription: m.roleDescription ?? "", isActive: true, adapter: m.adapter ?? null,
    executablePath: null, runtimeStatus: null, tags: "", createdAt: 0,
  }));
}

export function ReplayPanel({ initial, onTheme, theme, initialLayout = "workbench", initialLight = false }: Props) {
  const [layout, setLayout] = useState(initial?.layout ?? initialLayout);
  const [light, setLight] = useState(initial?.light ?? initialLight);
  const [data, setData] = useState<ReplayData | null>(initial ?? null);
  const [position, setPosition] = useState(initial ? 1 : 0);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);
  const [error, setError] = useState("");
  const [mode, setMode] = useState<"chat" | "runs">("chat");
  const [selected, setSelected] = useState<string | null>(null);
  const [pageSize, setPageSize] = useState(PAGE);
  const [eventSize, setEventSize] = useState(PAGE);
  const scroller = useRef<HTMLDivElement>(null);
  const inputRead = useRef(0);
  const steps = useMemo(() => data ? makeTimeline(data) : [], [data]);
  const delays = useMemo(() => replayDelays(steps), [steps]);
  const members = useMemo(() => data ? replayMembers(data) : [], [data]);
  const project = useMemo(() => data ? createReplayProjector(data, steps) : null, [data, steps]);
  const frame = useMemo(() => project?.(position) ?? null, [project, position]);
  const at = steps[position - 1]?.at ?? steps[0]?.at ?? 0;

  useEffect(() => {
    if (!playing) return;
    const start = performance.now();
    const base = delays[position - 1] ?? 0;
    let next = position;
    let raf = 0;
    const tick = (now: number) => {
      while (next < delays.length && delays[next] <= base + (now - start) * speed) next++;
      setPosition(next);
      if (next >= delays.length) setPlaying(false);
      else raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
    // Re-anchor only on explicit play/speed changes, not on each rendered frame.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [playing, speed, delays]);

  useEffect(() => {
    const el = scroller.current;
    if (el && mode === "chat") el.scrollTop = el.scrollHeight;
  }, [position, mode]);

  const visible = useMemo(() => {
    const messages = frame?.messages.slice(-pageSize) ?? [];
    return {
      parts: new Map(messages.map((m) => [m.id, recordedParts(m.content)])),
      messages: messages.map((m) => ({ ...m, groupId: data?.group.id ?? "", ...projectContentForList(m.content) })),
    };
  }, [data, frame, pageSize]);

  function seek(value: number) {
    setPlaying(false);
    setPosition(Math.min(steps.length, Math.max(0, value)));
  }

  function loadReplay(parsed: ReplayData, startAt = 0) {
    setData(parsed);
    setLayout(parsed.layout ?? initialLayout);
    setLight(parsed.light ?? initialLight);
    onTheme(parsed.theme);
    setPosition(startAt);
    setMode("chat");
    setSelected(null);
    setPageSize(PAGE);
    setEventSize(PAGE);
  }

  async function readFile(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    const request = ++inputRead.current;
    setError("");
    setPlaying(false);
    try {
      if (file.size > MAX_FILE) throw new Error("文件超过 128 MiB。请为该群生成较小的回放文件。");
      const parsed = validateReplay(JSON.parse(await file.text()));
      if (request !== inputRead.current) return;
      loadReplay(parsed);
    } catch (reason) {
      if (request === inputRead.current) {
        setError(reason instanceof SyntaxError ? "无法读取 JSON，请选择 WorkPanel 的导出文件。" : (reason as Error).message);
      }
    }
  }

  const runs: TaskRun[] = frame?.runs.map((r) => ({ ...r, groupId: data?.group.id ?? "" })) ?? [];
  const currentRun = runs.find((run) => run.id === selected);
  const memberName = (id: string) => members.find((m) => m.id === id)?.displayName ?? "已移除成员";
  const currentRunEvents = (frame?.events ?? []).filter((e) => selected === null || e.runId === selected);
  const attachmentNames = (data?.attachments ?? []).filter((a) => a.createdAt <= at && visible.messages.some((m) => m.id === a.messageId));

  return (
    <PageShell density="compact" className={`wp-replay${layout === "workbench" ? ` pv-root${light ? " light" : ""}` : ""}`}>
      <PageHeader
        title="群聊回放"
        description={!data ? "打开 WorkPanel 导出的日志，本机解析，不会上传。" :
          <>{data.group.name} · {data.provenance === "workpanel-export" ? "WorkPanel 导出" : "公开证据复刻 · 非原始群聊"} · {data.messages.length} 条消息 / {data.runs.length} 次运行</>}
        actions={<label className="wp-replay-file">导入回放
          <input type="file" accept=".json,application/json" aria-label="导入回放文件" onChange={(e) => void readFile(e)} />
        </label>}
      />
      {error && <p role="alert" className="run-error">{error}</p>}
      {!data ? <div className="wp-replay-empty">
        <p>选择一个 .wpreplay.json 文件。群日志从 WorkPanel 主机只读导出。</p>
        <UiButton onClick={() => { ++inputRead.current; setError(""); loadReplay(validateReplay(sample), 1); }}>载入 RSI 公开示例</UiButton>
      </div> :
        <>
          {data.provenance === "public-reconstruction" && <p className="wp-replay-note">根据公开复盘重建；对话与时间是示意，不能当作逐字实录。</p>}
          <div className="wp-replay-controls" role="group" aria-label="播放控制">
            <UiButton onClick={() => {
              if (playing) setPlaying(false);
              else { if (position >= steps.length) setPosition(0); setPlaying(true); }
            }} disabled={!steps.length}>{playing ? "暂停" : "播放"}</UiButton>
            <UiButton onClick={() => seek(position - 1)} disabled={position === 0}>上一步</UiButton>
            <UiButton onClick={() => seek(position + 1)} disabled={position === steps.length}>下一步</UiButton>
            <UiButton onClick={() => seek(0)} disabled={position === 0}>回到开头</UiButton>
            <label>速度 <select value={speed} onChange={(e) => setSpeed(Number(e.target.value))}>
              {[1, 2, 4, 16].map((s) => <option key={s} value={s}>{s}×</option>)}
            </select></label>
            <label>布局 <select value={layout} onChange={(e) => setLayout(e.target.value === "classic" ? "classic" : "workbench")}>
              <option value="workbench">工作台</option><option value="classic">经典</option>
            </select></label>
            {layout === "workbench" ? <label>主题 <select value={light ? "light" : "dark"} onChange={(e) => setLight(e.target.value === "light")}>
              <option value="dark">深色</option><option value="light">浅色</option>
            </select></label> : <label>主题 <select value={theme} onChange={(e) => onTheme(e.target.value as ThemeId)}>
              {THEMES.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}
            </select></label>}
          </div>
          <div className="wp-replay-position">
            <input type="range" aria-label="回放位置" min={0} max={steps.length} value={position} onChange={(e) => seek(Number(e.target.value))} />
            <output>{position}/{steps.length} {position > 0 && ` · ${labelStep(steps[position - 1])} · ${formatDate(at)}`}</output>
          </div>
          <div className="wp-replay-modes" role="group" aria-label="回放视图">
            <UiButton aria-pressed={mode === "chat"} onClick={() => setMode("chat")}>协作</UiButton>
            <UiButton aria-pressed={mode === "runs"} onClick={() => { setSelected(null); setMode("runs"); }}>运行 · {runs.length}</UiButton>
          </div>
          {mode === "chat" ?
            <div className="message-list-shell wp-replay-content">
              <div className={layout === "workbench" ? "transcript" : "message-list"} ref={scroller}>
                {(frame?.messages.length ?? 0) > pageSize &&
                  <UiButton onClick={() => setPageSize((n) => n + PAGE)}>显示更早的消息</UiButton>}
                {!visible.messages.length && <p className="wp-replay-empty">{position === 0 ? "点击播放，或拖动进度查看记录。" : "此处尚无聊天消息。"}</p>}
                {layout === "workbench" ? visible.messages.map((message, i) => (
                  <Fragment key={message.id}>
                    {(i === 0 || dayLabel(message.createdAt) !== dayLabel(visible.messages[i - 1].createdAt)) &&
                      <div className="dateLine">{dayLabel(message.createdAt)}</div>}
                    <PreviewMessage message={message} members={members} viewerMemberId={data.viewerMemberId}
                      run={runs.find((run) => run.outputMessageId === message.id)} recorded={visible.parts.get(message.id)}
                      onOpenRun={(run) => { setSelected(run.id); setMode("runs"); }} />
                  </Fragment>
                )) :
                  <ChatTranscript messages={visible.messages} members={members} runs={runs}
                    viewerMemberId={data.viewerMemberId} replay={{ now: at, parts: visible.parts }}
                    onOpenRun={(run) => { setSelected(run.id); setMode("runs"); }} />}
                {!!attachmentNames.length && <details className="wp-replay-attachments"><summary>已出现的附件 · {attachmentNames.length}</summary>
                  <ul>{attachmentNames.map((a) => <li key={a.id}>{a.fileName}（{a.size} 字节，仅元数据）</li>)}</ul>
                </details>}
              </div>
            </div>
            : <div className="wp-replay-content wp-replay-runs">
              {currentRun ?
                <RunDetails run={currentRun} member={members.find((member) => member.id === currentRun.agentMemberId)}
                  now={at} parent={runs.find((r) => r.id === currentRun.parentRunId) ?? null}
                  onClose={() => setSelected(null)} />
                : <>
                  <h2>执行列表</h2>
                  {!runs.length && <p>此处尚无运行。</p>}
                  <ul>{runs.map((run) => <li key={run.id}>
                    <UiButton onClick={() => setSelected(run.id)}>{memberName(run.agentMemberId)} · {run.status} · {formatDate(run.createdAt)}</UiButton>
                  </li>)}</ul>
                </>}
              <h2>执行事件</h2>
              {!currentRunEvents.length && <p>此处尚无持久化事件。</p>}
              {currentRunEvents.length > eventSize && <UiButton onClick={() => setEventSize((n) => n + PAGE)}>显示更早的运行事件</UiButton>}
              <ol>{currentRunEvents.slice(-eventSize).map((event) => <li key={event.id}>
                <details><summary>{formatDate(event.createdAt)} · {labelStep({ kind: "event", at: event.createdAt, event })} · {
                  memberName(runs.find((r) => r.id === event.runId)?.agentMemberId ?? "")}</summary>
                  {event.kind === "phase" && <p>{phaseLabel(event.payload)}</p>}
                  <pre>{event.payload}</pre>
                </details>
              </li>)}</ol>
            </div>}
        </>}
    </PageShell>
  );
}

function phaseLabel(payload: string) {
  try {
    const phase: unknown = JSON.parse(payload)?.phase;
    return typeof phase === "string" ? PHASE_LABEL[phase] ?? phase : "";
  } catch {
    return "";
  }
}
