import { useRef, useState } from "react";
import { api } from "../api";
import { UiButton } from "../components/ui";
import type { Member, ProjectVersion, Wave, WaveProgress } from "../types";

const stageLabels = { plan: "管理员规划中", work: "按计划执行中", check: "管理员验收中", done: "验收通过" };
const taskLabels: Record<string, string> = {
  pending: "待派发", queued: "等待执行", running: "执行中", awaiting_review: "待审查",
  changes_requested: "要求修改", interrupted: "已中断", failed: "执行失败", cancelled: "已取消",
  completed: "已完成", skipped: "已跳过", paused: "已暂停",
};

function finished(wave: Wave) {
  return ["done", "completed", "skipped"].includes(wave.status);
}

function roundLabel(wave: Wave, row: WaveProgress | undefined) {
  if (finished(wave)) return wave.status === "skipped" ? "已跳过" : "已完成";
  if (wave.playState === "playing") return row ? stageLabels[row.stage] : "执行中";
  return wave.status === "pending" && !row ? "待规划" : "已暂停";
}

type Props = {
  version: ProjectVersion;
  waves: Wave[];
  progress?: WaveProgress[];
  members: Member[];
  canManage: boolean;
  senderMemberId: string | null;
  busy: boolean;
  dirty: boolean;
  run: (key: string, work: () => Promise<void>, report?: (message: string) => void) => Promise<void>;
  onGotoChat?: () => void;
};

// Only the server decides when a Wave is accepted. A paused plan may still
// receive the final result of its current task before the user resumes it.
export function WaveExecution({ version, waves, progress, members, canManage, senderMemberId, busy, dirty, run, onGotoChat }: Props) {
  const activeRound = useRef<HTMLElement>(null);
  const [issue, setIssue] = useState("");
  if (!waves.length) return null;
  const rounds = [...waves].sort((a, b) => a.idx - b.idx);
  const rows = new Map(progress?.map(item => [item.waveId, item]));
  const names = new Map(members.map(member => [member.id, member.displayName]));
  const current = rounds.find(w => !finished(w));
  const approved = version.status === "ready" || version.status === "wave_running";
  const started = version.status === "wave_running";
  const playing = rounds.some(w => w.playState === "playing" && !finished(w));
  const awaiting = version.status === "awaiting_acceptance";
  const start = () => {
    if (!senderMemberId || dirty || playing) return;
    void run("start", async () => {
      await api.playVersion(version.id, senderMemberId);
      setIssue("");
    }, setIssue);
  };
  const pause = () => void run("pause", async () => {
    await api.pauseVersion(version.id);
    setIssue("");
  }, setIssue);

  return (
    <section className="wave-execution" aria-label="Wave 进度">
      <header>
        <h3>Wave 进度</h3>
        <span role="status">已完成 {rounds.filter(finished).length} / {rounds.length} 轮</span>
      </header>
      {awaiting && <p>各轮执行已结束，等待版本验收。</p>}
      {canManage && approved && current && <>
        {started && <p>{playing ? "暂停后不再派发新任务，当前任务仍可完成。" :
          "执行已暂停，已完成的任务会保留。如有待决任务，请先在群队列中处理。"}</p>}
        <div className="version-actions">
          {playing ?
            <UiButton type="button" disabled={busy} onClick={pause}>暂停执行</UiButton> :
            <UiButton type="button" variant="primary" disabled={busy || dirty || !senderMemberId} onClick={start}>
              {started ? "继续执行" : "开始执行"}
            </UiButton>}
          {issue && <p role="alert">{issue}</p>}
        </div>
      </>}
      {(started || awaiting) && <div className="version-actions">
        {started && current && rounds.length > 1 && <UiButton type="button" onClick={() => {
          activeRound.current?.focus();
          activeRound.current?.scrollIntoView({ block: "nearest" });
        }}>定位当前轮</UiButton>}
        {onGotoChat && <UiButton type="button" onClick={onGotoChat}>返回协作</UiButton>}
      </div>}
      {rounds.map(wave => {
        const row = rows.get(wave.id);
        const tasks = row?.tasks ?? [];
        const done = tasks.filter(task => task.status === "completed").length;
        const feedback = row?.reason || wave.summary;
        return (
          <article key={wave.id} ref={wave === current ? activeRound : null} tabIndex={-1}
            aria-label={`第 ${wave.idx} 轮`} aria-current={wave === current ? "step" : undefined}>
            <header>
              <h4>第 {wave.idx} 轮 · {wave.title}</h4>
              <span role={wave === current ? "status" : undefined}>{roundLabel(wave, row)}</span>
            </header>
            {feedback && <p className="wave-reason">{feedback}</p>}
            {tasks.length > 0 && <>
              <label>
                <span>已完成 {done} / {tasks.length} 项</span>
                <progress value={done} max={tasks.length} />
              </label>
              <ol>
                {tasks.map((task, index) => (
                  <li key={task.runId ?? index}>
                    <strong>{names.get(task.memberId) ?? "未知成员"} · {taskLabels[task.status] ?? "状态未知"}</strong>
                    <p>{task.instruction}</p>
                  </li>
                ))}
              </ol>
            </>}
          </article>
        );
      })}
    </section>
  );
}
