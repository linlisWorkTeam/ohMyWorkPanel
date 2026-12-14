import { useState } from "react";
import { api } from "../api";
import { ButtonGroup, UiButton } from "../components/ui";
import type { Goal, GoalChangeInput, GoalProposal, GoalRevision } from "../types";
import { formatTime } from "./labels";
import type { GoalAction } from "./GoalDetail";

const labels = {
  pause: "暂停目标", revise: "修改并暂停目标", resume: "恢复目标", abort: "终止目标",
};
const fields = [
  ["objective", "目标"], ["criteria", "验收标准"], ["constraints", "约束"], ["plan", "执行计划"],
] as const;

type ChangesProps = {
  goal: Goal; proposal: GoalProposal; busy: boolean; canManage: boolean; blocked: boolean; act: GoalAction;
};

function currentValues(goal: Goal) {
  return {
    objective: goal.objective, plan: goal.brief?.plan || goal.work?.plan,
    criteria: goal.brief?.criteria, constraints: goal.brief?.constraints,
  };
}

export function GoalChanges({ goal, proposal, busy, canManage, blocked, act }: ChangesProps) {
  const [confirmAbort, setConfirmAbort] = useState(false);
  const { action, decisionId } = proposal;
  const owner = canManage && proposal.canApply === true;
  const current = currentValues(goal);
  const needsApproval = goal.status === "awaiting_approval";
  function decide(decision: GoalChangeInput["decision"]) {
    if (!canManage || busy || (decision === "apply" && (!owner || blocked))) return;
    void act(() => api.decideGoalChange({ goalId: goal.id, decisionId, decision }));
  }
  return (
    <section className="goal-change" aria-label="待确认的调整">
      <h3>待确认的调整 · {labels[action]}</h3>
      <dl className="goal-comparison">
        {fields.map(([field, label]) => {
          const next = proposal[field];
          const unchanged = next == null || next === current[field];
          return (
            <div key={field}>
              <dt>{label}</dt>
              <dd><span>当前</span><p>{current[field] || "未设置"}</p></dd>
              {unchanged ? <dd><span>保持不变</span></dd>
                : <dd><span>建议</span><p>{next || "清空"}</p></dd>}
            </div>
          );
        })}
      </dl>
      {(action === "pause" || action === "revise") && (
        needsApproval
          ? <p>采纳后撤销旧委派，保留历史证据，仍需单独批准本轮。批准后按新计划复查。</p>
          : <p>确认后将暂停目标，本轮任务和旧终验失效。保留历史证据，恢复后按新计划复查。</p>
      )}
      {action === "abort" && <p>终止后保留历史，此目标无法恢复。</p>}
      {goal.autoAdvance && <p>
        等待确认期间暂不自动派发。
        {goal.status === "active" && "拒绝后会恢复自动推进，可能继续产生费用。"}
        {action !== "abort" && (needsApproval
          ? "批准本轮后会自动调用模型，可能继续产生费用。"
          : "恢复目标后会自动调用模型，可能继续产生费用。")}
      </p>}
      {!owner && <p>等待发起人确认。</p>}
      {canManage && <>
        <p className="goal-secondary">拒绝会保留原有目标和执行设置。直接更改目标状态会使这条建议失效。</p>
        {owner && confirmAbort ? <>
          <p role="alert">确定终止“{goal.objective}”？此操作无法撤销。</p>
          <ButtonGroup align="start">
            <UiButton disabled={busy} onClick={() => setConfirmAbort(false)}>取消</UiButton>
            <UiButton variant="danger" disabled={busy || blocked} onClick={() => decide("apply")}>确认终止目标</UiButton>
          </ButtonGroup>
        </> : (
          <ButtonGroup align="start">
            {owner && <UiButton variant={action === "abort" ? "danger" : "primary"} disabled={busy || blocked}
              onClick={() => action === "abort" ? setConfirmAbort(true) : decide("apply")}>采纳调整</UiButton>}
            <UiButton disabled={busy} onClick={() => decide("reject")}>拒绝调整</UiButton>
          </ButtonGroup>
        )}
      </>}
    </section>
  );
}

export function ChangeHistory({ history }: { history?: GoalRevision[] }) {
  if (!history?.length) return null;
  return (
    <details className="goal-revisions">
      <summary>调整历史 · {history.length} 条</summary>
      {history.slice().reverse().map((entry, index) => (
        <article key={history.length - index}>
          <strong>{formatTime(entry.at)} · {labels[entry.action]}前</strong>
          <dl className="goal-comparison">
            {fields.map(([field, label]) => (
              <div key={field}>
                <dt>{label}</dt>
                <dd><p>{entry[field] || "未设置"}</p></dd>
              </div>
            ))}
          </dl>
        </article>
      ))}
    </details>
  );
}
