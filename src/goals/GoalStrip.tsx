import { lazy, Suspense } from "react";
import type { Group, Goal, Member } from "../types";
import { GOAL_STATUS_LABEL } from "./labels";
import { pendingChange, selectedGoal } from "./goalState";
import type { GoalList } from "./useGoalList";
import "./goalStrip.css";

const Page = lazy(() => import("./GoalsPage").then(module => ({ default: module.GoalsPage })).catch(() => ({
  default: () => <p role="alert">无法加载目标页，请刷新页面重试。</p>,
})));

export function GoalWorkspace(props: { group: Group; members: Member[]; feed: GoalList; canManage: boolean }) {
  return <Suspense fallback={<p role="status">正在加载目标…</p>}><Page {...props} /></Suspense>;
}

export function GoalStrip({ goals, onOpen }: { goals: Goal[]; onOpen: () => void }) {
  const goal = selectedGoal(goals);
  if (!goal) return null;
  if (pendingChange(goal)) {
    return (
      <button type="button" className="goal-summary goal-change-link" onClick={onOpen} aria-label="查看目标调整">
        <strong>查看目标调整</strong>
        <span>{goal.objective}</span>
        <small>待确认</small>
      </button>
    );
  }
  return (
    <button className="goal-summary" type="button" onClick={onOpen} aria-label="查看目标详情">
      <strong>{GOAL_STATUS_LABEL[goal.status]}</strong>
      <span>{goal.objective}</span>
      <small>{goal.rounds.length} 轮</small>
    </button>
  );
}
