import { CliSessionStatus } from "../agents/CliSession";
import { RunVersion } from "../workflow/VersionScope";
import { UiButton } from "../components/ui";
import type { GroupState, TaskRun } from "../types";
import { RunDeliveryButton } from "./RunDelivery";
import "./runResult.css";

type Props = {
  run: TaskRun;
  scope: Pick<GroupState, "runs" | "reworks">;
  onOpenRun?: (run: TaskRun) => void;
  detail?: boolean;
};

export function RunResult({ run, scope, onOpenRun, detail = false }: Props) {
  const entry = scope.reworks?.[run.id];
  const original = entry && entry.originalRunId !== run.id
    ? scope.runs.find(r => r.groupId === run.groupId && r.id === entry.originalRunId)
    : undefined;
  const decision = entry?.decision;
  const showLink = entry && entry.originalRunId !== run.id && onOpenRun;
  return (
    <>
      <RunVersion runId={run.id} />
      <CliSessionStatus state={run.cliSession} detail={detail} />
      {entry && (!decision || detail || entry.feedback || showLink) && (
        <div className="run-rework">
          {decision ? detail && <strong>管理员决策</strong> :
            <strong>{entry.round > 0 ? `第 ${entry.round} 次返工 · 上限 3 次` : "首次交付"}</strong>}
          {entry.feedback && <p>{entry.feedback}</p>}
          {showLink && (original ?
            <UiButton type="button" size="sm" onClick={() => onOpenRun(original)}>查看原运行</UiButton> :
            <span>原运行已不在近期记录。</span>)}
        </div>
      )}
      {!decision && (detail || run.status === "awaiting_review") && run.errorMessage && <p className="run-error">{run.errorMessage}</p>}
      {!decision && <RunDeliveryButton run={run} />}
    </>
  );
}
