import { useState } from "react";
import { api } from "../api";
import { Badge, ButtonGroup, PageSection, UiButton } from "../components/ui";
import type { Goal, Member } from "../types";
import { GoalChanges, ChangeHistory } from "./GoalChanges";
import { GoalPlan } from "./GoalPlan";
import { acceptanceReady, pendingChange, validEvidence, type GoalVersions } from "./goalState";
import { GOAL_STATUS_LABEL, GOAL_STOP_LABEL, VERDICT_LABEL, formatTime } from "./labels";
import { summarizeRounds } from "./ledger";

export type GoalAction = (action?: () => Promise<Goal>) => Promise<void>;

export function AutoAdvance({ enabled, onChange, disabled, paused }: {
  enabled: boolean; disabled: boolean; paused?: boolean; onChange: (enabled: boolean) => void;
}) {
  return <div>
    <label className="goal-option">
      <input type="checkbox" checked={enabled} disabled={disabled} onChange={event => onChange(event.target.checked)} />
      自动推进
    </label>
    <p className="goal-secondary">{paused && "当前已暂停，恢复目标后才会按此设置推进。"}
      自动推进可能产生费用，面板不设费用上限。</p>
  </div>;
}

type Props = {
  goal: Goal; members?: Member[]; versions?: GoalVersions; occupied: boolean; project: boolean;
  canManage: boolean; busy: boolean; act: GoalAction;
};

export function GoalDetail({ goal, members, versions, occupied, project, canManage, busy, act }: Props) {
  const [confirm, setConfirm] = useState(false);
  const { id, versionId, status, acceptance, pauseReason, stopReason } = goal;
  const closed = status === "completed" || status === "aborted";
  const bound = versions?.versions.find(version => version.id === versionId);
  const stale = !!versionId && versions?.current?.id !== versionId;
  const actionable = !closed && canManage && project;
  const blocked = busy || stale || !!goal.inFlightRunId;
  const stats = summarizeRounds(goal.rounds);
  const oldLimits = Object.values(goal.budget).some(value => value > 0);
  const ready = acceptanceReady(goal);
  const change = project && pendingChange(goal);
  const startable = status === "draft" || status === "paused";
  return (
    <PageSection aria-label="目标详情" className="goal-detail">
      <div className="goal-meta">
        <Badge tone={status === "completed" ? "success" : status === "active" ? "accent" : "warning"}>
          {GOAL_STATUS_LABEL[status]}
        </Badge>
        <span>{versionId ? `绑定版本 · ${bound?.name ?? "暂无版本信息"}` : "独立目标"}</span>
        <span>{stats.total} 轮 · {stats.tokens} Token</span>
      </div>
      <h2>{goal.objective}</h2>
      {change && <GoalChanges key={change.decisionId} goal={goal} proposal={change} busy={busy}
        canManage={canManage} blocked={stale || (change.action === "resume" && occupied)} act={act} />}
      {!change && goal.brief?.criteria && <p className="goal-field"><strong>验收标准</strong>{goal.brief.criteria}</p>}
      {!change && goal.brief?.constraints && <p className="goal-field"><strong>约束</strong>{goal.brief.constraints}</p>}
      <p className="goal-secondary">{goal.requireApprovalEachRound ? "逐轮确认" : "无需逐轮确认"} · 达成后交由用户终验</p>
      {status === "paused" ? <div className="goal-pause" role="note">
        <strong>暂停原因 · {pauseReason || (stopReason && GOAL_STOP_LABEL[stopReason]) || "未提供"}</strong>
        {stopReason === "tokens_exhausted" && goal.budget.maxTokens > 0 &&
          <p>每次启动或恢复后，累计使用 {goal.budget.maxTokens.toLocaleString("zh-CN")} Token 时提醒并暂停。</p>}
        {oldLimits && <p>恢复后重新计数，保留历史记录。</p>}
      </div> : <>
        {stopReason && !pauseReason && <p>{GOAL_STOP_LABEL[stopReason]}</p>}
        {!closed && oldLimits && <p className="goal-note">保留旧版提醒值，到达后暂停。恢复即确认继续，重新计数。</p>}
      </>}
      {project && !closed && stale && <p className="goal-note">
        {versions ? "绑定版本已失效，不能继续推进。" : "正在核对绑定版本，暂时无法推进。"}
      </p>}
      <GoalPlan goal={goal} members={members} canAdvance={actionable && !stale && !change} />
      {goal.inFlightRunId && <p role="status">本轮执行中，关闭自动推进不会中断本轮委派或复查。</p>}
      {project && startable && occupied && <p className="goal-note">同群已有目标正在推进或等待确认，请先处理该目标。</p>}
      {acceptance && validEvidence(acceptance.evidence) &&
        <div className="goal-receipt">
          <h3>第 {acceptance.roundIndex + 1} 轮 · 达成证据</h3>
          <ol>{acceptance.evidence.map((text, i) => <li key={i}>{text}</li>)}</ol>
        </div>}
      {status === "awaiting_acceptance" && !ready &&
        <p role="alert">未能核对本轮证据，请刷新目标。</p>}
      {actionable
        ? <AutoAdvance enabled={goal.autoAdvance} paused={status === "paused"} disabled={busy || (stale && !goal.autoAdvance)}
            onChange={enabled => void act(() => api.setGoalAutoAdvance(id, enabled))} />
        : <p className="goal-secondary">自动推进 · {goal.autoAdvance ? "已开启" : "已关闭"}{status === "paused" && "（目标已暂停）"}</p>}
      {canManage && !closed && (confirm ? (
        <div className="goal-stack">
          <p>终止后保留历史，不能再恢复此目标。</p>
          <ButtonGroup align="start">
            <UiButton disabled={busy} onClick={() => setConfirm(false)}>取消</UiButton>
            <UiButton disabled={busy} variant="danger" onClick={() => void act(() => api.abortGoal(id))}>确认终止</UiButton>
          </ButtonGroup>
        </div>
      ) : (
        <ButtonGroup align="start">
          {project && startable && (
            <UiButton variant="primary" disabled={blocked || occupied} onClick={() => void act(() => api.startGoal(id))}>
              {status === "draft" ? "启动目标" : "恢复目标"}
            </UiButton>
          )}
          {project && status === "active" && <>
            <UiButton variant="primary" disabled={blocked} onClick={() => void act(() => api.advanceGoal(id))}>推进一轮</UiButton>
            <UiButton disabled={busy} onClick={() => void act(() => api.pauseGoal(id))}>暂停目标</UiButton>
          </>}
          {project && status === "awaiting_approval" && (
            <UiButton variant="primary" disabled={blocked} onClick={() => void act(() => api.approveGoal(id))}>批准本轮</UiButton>
          )}
          {project && ready && acceptance && <>
            <UiButton variant="primary" disabled={blocked} onClick={() => void act(() => api.decideGoalAcceptance({
              goalId: id, decisionId: acceptance.decisionId, decision: "accept",
            }))}>通过终验</UiButton>
            <UiButton disabled={busy} onClick={() => void act(() => api.decideGoalAcceptance({
              goalId: id, decisionId: acceptance.decisionId, decision: "return",
            }))}>退回</UiButton>
          </>}
          <UiButton disabled={busy} variant="danger" onClick={() => setConfirm(true)}>终止目标</UiButton>
        </ButtonGroup>
      ))}
      <ChangeHistory history={goal.brief?.history} />
      <div className="goal-history">
        <h3>轮次记录</h3>
        {!stats.total && <p className="goal-secondary">还没有执行记录。</p>}
        {goal.rounds.slice().reverse().map(round =>
          <article key={round.index}>
            <div className="goal-meta">
              <strong>第 {round.index + 1} 轮 · {VERDICT_LABEL[round.verdict]}</strong>
              <span>{round.tokensUsed} Token · 结束于 {formatTime(round.finishedAt)}</span>
            </div>
            <p>{round.summary}</p>
            {round.index !== acceptance?.roundIndex && validEvidence(round.evidence) &&
              <ol>{round.evidence.map((text, i) => <li key={i}>{text}</li>)}</ol>}
          </article>)}
      </div>
    </PageSection>
  );
}
