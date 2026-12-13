import type { Goal, GoalStep, Member } from "../types";
import { priorityNames } from "../chat/Collaboration";

const actions = { plan: "管理员规划", assign: "委派", retry: "重试", reassign: "改派" };
const results = { planned: "已计划", running: "执行中", completed: "已完成", failed: "失败", cancelled: "已取消" };

function stepLabel(step: GoalStep, members: Member[]) {
  if (step.action === "plan") return actions.plan;
  const member = members.find(item => item.id === step.memberId);
  return `${actions[step.action]} · ${member?.displayName || "已移除成员"}`;
}

function nextAction(goal: Goal, step: GoalStep) {
  if (!step.memberId || step.status !== "planned" || !goal.requireApprovalEachRound) return;
  if (goal.status === "awaiting_approval") return "批准本轮后才能继续下一项委派。";
  if (goal.status === "active" && !goal.inFlightRunId) {
    return goal.autoAdvance ? "已批准，等待自动派发。" : "已批准，点击“推进一轮”派发任务。";
  }
}

// Only public summaries are reviewable here. Never fall back to the private
// instruction, a run id or raw adapter output when a summary is missing.
export function GoalPlan({ goal, members = [], canAdvance }: { goal: Goal; members?: Member[]; canAdvance: boolean }) {
  const { work } = goal;
  const plan = goal.brief?.plan || work?.plan;
  if (!plan) return null;
  const history = work?.history ?? [];
  const latest = history.at(-1);
  const samePlan = latest?.plan === plan;
  const hint = canAdvance && samePlan && latest && nextAction(goal, latest);
  return (
    <section className="goal-plan" aria-label="管理员计划">
      <div className="goal-meta">
        <h3>管理员计划</h3>
        <strong>{priorityNames[work?.priority ?? "normal"]}</strong>
      </div>
      <p className="goal-content">{plan}</p>
      <p className="goal-secondary">优先级只影响与普通等待任务的顺序，不打断正在执行的任务。</p>
      {latest && <>
        {samePlan && <div role="status">
          <strong>{stepLabel(latest, members)} · {results[latest.status]}</strong>
          {hint && <p>{hint}</p>}
        </div>}
        {samePlan && latest.summary && <p className="goal-content">{latest.summary}</p>}
        <details>
          <summary>计划与委派记录 · {history.length} 条</summary>
          <ol>
            {history.slice().reverse().map((step, i) => (
              <li key={history.length - i}>
                <div className="goal-meta">
                  <strong>第 {step.roundIndex + 1} 轮 · {stepLabel(step, members)}</strong>
                  <span>{priorityNames[step.priority]} · {results[step.status]}</span>
                </div>
                <p className="goal-content">{step.plan}</p>
                {step.summary && <p className="goal-content">{step.summary}</p>}
              </li>
            ))}
          </ol>
        </details>
      </>}
    </section>
  );
}
