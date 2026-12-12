import { useState } from "react";
import { api } from "../api";
import { FormField, UiButton } from "../components/ui";
import type { Clarification, ProjectVersion, Wave } from "../types";
import { chooseDraft, fieldsFrom, reviewState, type RoadmapEdit } from "./roadmapReview";
import { useRoadmapSession } from "./VersionScope";

const PHASE_LABEL: Record<string, string> = {
  assign: "原始需求分配",
  clarify: "需求澄清",
  design: "需求设计",
  develop: "迭代开发",
  verify: "测试灰度验收",
  summary: "总结",
};

function finished(w: Wave) {
  return ["done", "completed", "skipped"].includes(w.status);
}

type Props = {
  version: ProjectVersion;
  clarification?: Clarification | null;
  waves: Wave[];
  canManage: boolean;
  senderMemberId: string | null;
  busy: boolean;
  run: (key: string, work: () => Promise<void>, report?: (message: string) => void) => Promise<void>;
  onGotoChat?: () => void;
};

const textFields = [
  ["oneLiner", "一句话"], ["what", "What"], ["who", "Who"], ["how", "How"],
] as const;

export default function RoadmapEditor({ version, clarification, canManage, waves, busy, senderMemberId, run, onGotoChat }: Props) {
  const { edits } = useRoadmapSession();
  const key = JSON.stringify([version.groupId, version.id]);
  const [local, setLocal] = useState(() => canManage ? edits.get(key) : undefined);
  const [saveIssue, setSaveIssue] = useState("");
  const [cancelAsk, setCancelAsk] = useState(false);
  const [releasing, setReleasing] = useState(false);
  const saved = fieldsFrom(version);
  const edit = local ?? { original: saved, fields: saved };
  const { fields } = edit;
  const draft = clarification?.draft;
  const review = reviewState(saved, edit, draft);
  const stale = review === "changed" || review === "withdrawn";
  const approved = version.status === "ready" || version.status === "wave_running";
  const canStart = waves.some(w => !finished(w)) && !waves.some(w => w.playState === "playing");
  const asking = version.status === "asking";
  const canApprove = version.status === "planning" && !clarification && !waves.length;
  const blocked = busy || !!local;
  const update = (next?: RoadmapEdit) => {
    if (next) edits.set(key, next);
    else edits.delete(key);
    setLocal(next);
    setReleasing(false);
  };
  const change = (field: keyof typeof fields, value: string) => {
    const next = { ...fields, [field]: value };
    update(!edit.review && JSON.stringify(saved) === JSON.stringify(next) ? undefined : { ...edit, fields: next });
  };

  const save = () => {
    if (!canManage || busy || stale || review === "pending") return;
    void run("roadmap", async () => {
      await api.updateVersionRoadmap(version.id, {
        ...fields,
        requesterMemberId: senderMemberId ?? undefined,
        reviewedDraftRunId: review === "reviewed" ? draft?.runId : undefined,
      });
      // Do not erase newer edits made after leaving and reopening this version.
      if (edits.get(key) === local) update();
      setSaveIssue("");
    }, setSaveIssue);
  };

  return <>
    {(clarification || asking) && (
      <section className="roadmap-clarification" aria-label="需求澄清">
        <h3>需求澄清</h3>
        {clarification?.turns.length ? (
          <ol>{clarification.turns.map(turn => <li key={turn.runId}>{turn.question}</li>)}</ol>
        ) : !draft && <p>等待管理员 Agent 回复。</p>}
        {onGotoChat && <UiButton type="button" onClick={onGotoChat}>返回协作</UiButton>}
        {draft && <>
          <strong>管理员初稿 · 尚未保存</strong>
          <dl>{textFields.map(([field, label]) =>
            <div key={field}><dt>{label}</dt><dd>{draft[field] || "未提供"}</dd></div>,
          )}</dl>
          {canManage && !stale && <>
            <p>载入会替换下方表单。保留原文可继续使用载入前的内容。选择后仍需保存。</p>
            <div className="version-actions">
              <UiButton type="button" disabled={busy || (review === "reviewed" && edit.review?.choice === "load")}
                onClick={() => update(chooseDraft(edit, draft, "load"))}>载入初稿</UiButton>
              <UiButton type="button" disabled={busy || (review === "reviewed" && edit.review?.choice === "keep")}
                onClick={() => update(chooseDraft(edit, draft, "keep"))}>保留原文</UiButton>
            </div>
            <p role="status">{review === "pending" ? "请先审阅本次初稿。" :
              edit.review?.choice === "load" ? "初稿已载入，可继续编辑。" : "已保留原文，可继续编辑。"}</p>
          </>}
        </>}
        {asking && canManage && (cancelAsk ? (
          <div className="version-actions">
            <p>退出将放弃本轮澄清建议，保留历史消息和已保存的路线图。</p>
            <UiButton type="button" disabled={busy} onClick={() => setCancelAsk(false)}>继续澄清</UiButton>
            <UiButton type="button" disabled={busy} onClick={() => void run("cancel-ask", async () => {
              await api.cancelVersionAsk(version.id);
              setCancelAsk(false);
            })}>确认退出</UiButton>
          </div>
        ) : <UiButton type="button" disabled={busy} onClick={() => setCancelAsk(true)}>退出 Ask</UiButton>)}
      </section>
    )}

    <form className="version-roadmap" onSubmit={event => { event.preventDefault(); save(); }}>
      <h3>路线图</h3>
      {stale && <div className="version-actions">
        <p role="alert">{review === "changed" ? "已保存的路线图发生变化。" : "初稿已失效。"}下方保留了本地编辑，请确认后再保存。</p>
        <UiButton type="button" disabled={busy} onClick={() => update({ original: saved, fields })}>继续使用本地编辑</UiButton>
        <UiButton type="button" disabled={busy} onClick={() => update()}>恢复已保存内容</UiButton>
      </div>}
      <FormField label="名称"><input name="name" value={fields.name} disabled={!canManage || busy} onChange={e => change("name", e.target.value)} /></FormField>
      {textFields.map(([field, label]) =>
        <FormField key={field} label={label}>
          {field === "oneLiner" ?
            <input name={field} value={fields[field]} disabled={!canManage || busy} onChange={e => change(field, e.target.value)} /> :
            <textarea name={field} value={fields[field]} disabled={!canManage || busy} rows={field === "what" ? 3 : 2}
              onChange={e => change(field, e.target.value)} />}
        </FormField>,
      )}
      {canManage && <>
        {saveIssue && <p role="alert">{saveIssue}</p>}
        {version.status === "planning" && waves.length > 0 && <p>已有 Wave 尚未获批，当前不能重新审批或执行。</p>}
        {local && <p>有未保存的编辑，仅保留在当前登录会话中。</p>}
        {asking && <p>保存路线图会结束本次澄清。</p>}
        {canApprove && <p>填写并保存一句话或 What，批准后将生成 Wave。开始执行需要单独操作。</p>}
        {approved && <p>路线图已批准。继续修改不会重置执行进度。</p>}
        <div className="version-actions">
          <UiButton type="submit" disabled={busy || stale || review === "pending" || !fields.name.trim()}>保存 Roadmap</UiButton>
          {canApprove && <>
            <UiButton type="button" disabled={blocked || !senderMemberId}
              onClick={() => void run("ask", async () => {
                if (!senderMemberId) return;
                await api.startVersionAsk(version.id, senderMemberId);
                onGotoChat?.();
              })}>开始 Ask</UiButton>
            <UiButton type="button" variant="primary" disabled={blocked || !(saved.what.trim() || saved.oneLiner.trim())}
              onClick={() => void run("approve", async () => { await api.approveVersionWaves(version.id); })}>
              批准路线图
            </UiButton>
          </>}
          {approved && <>
            <UiButton type="button" variant="primary" disabled={blocked || !senderMemberId || !canStart}
              onClick={() => void run("start", async () => {
                if (!senderMemberId) return;
                await api.playVersion(version.id, senderMemberId);
                onGotoChat?.();
              })}>开始执行</UiButton>
            {waves.some(w => w.playState === "playing") &&
              <UiButton type="button" disabled={busy} onClick={() => void run("pause", async () => {
                await api.pauseVersion(version.id);
              })}>暂停</UiButton>}
          </>}
          {version.status === "awaiting_release" && (releasing ? (
            <div className="version-release" role="group" aria-label="发布确认">
              <p>发布后，{version.name} 将永久锁定。历史保留，下一版本需要手动创建。本操作只记录发布状态。</p>
              <UiButton type="button" disabled={busy} onClick={() => setReleasing(false)}>取消</UiButton>
              <UiButton type="button" variant="primary" disabled={blocked}
                onClick={() => void run(`rel-${version.id}`, () => api.releaseVersion(version.id).then(() => undefined))}>
                确认发布
              </UiButton>
            </div>
          ) : (
            <UiButton type="button" disabled={blocked} onClick={() => setReleasing(true)}>标记已发布</UiButton>
          ))}
        </div>
      </>}
    </form>

    <div className="wave-list">
      <h3>Waves</h3>
      {waves.length === 0 ? (
        <p className="version-workspace-hint">暂无 Wave。</p>
      ) : (
        waves.map((wave) => (
          <div key={wave.id} className={`wave-row ${wave.playState}`}>
            <div>
              <strong>W{wave.idx}. {wave.title}</strong>
              <span>{wave.status} · {PHASE_LABEL[wave.phase] ?? wave.phase}</span>
              {wave.summary && <p>{wave.summary}</p>}
            </div>
            {canManage && approved && !finished(wave) && (
              <div className="version-actions">
                {wave.playState !== "playing" ? (
                  <button type="button" className="pm-btn sm" disabled={blocked || !senderMemberId} title="播放" onClick={() => void run(`wplay-${wave.id}`, async () => {
                    if (!senderMemberId) throw new Error("无发送者");
                    await api.playWave(wave.id, senderMemberId);
                    onGotoChat?.();
                  })}>▶</button>
                ) : (
                  <button type="button" className="pm-btn sm" disabled={busy} onClick={() => void run(`wpause-${wave.id}`, () => api.pauseWave(wave.id).then(() => undefined))}>⏸</button>
                )}
                <button type="button" className="pm-btn sm" disabled={blocked} onClick={() => void run(`wadv-${wave.id}`, () => api.advanceWave(wave.id).then(() => undefined))}>下一阶段</button>
              </div>
            )}
          </div>
        ))
      )}
    </div>
  </>;
}
