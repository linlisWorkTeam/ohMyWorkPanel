import { UiButton } from "../components/ui";
import { runStatusLabel } from "../members/RunDetails";
import type { GroupState, TaskRun } from "../types";
import "./archive.css";

// Some cancelled or failed tasks never produced a message. Use only the runs
// returned by the authorized group snapshot, including their historical members.
export function ArchivedRuns({ state, onOpen }: { state: GroupState; onOpen: (run: TaskRun) => void }) {
  const { group, members, runs } = state;
  if (!group.archived) return null;
  const history = runs.filter(run => run.groupId === group.id)
    .sort((a, b) => b.createdAt - a.createdAt || b.id.localeCompare(a.id));
  const names = new Map(members.filter(member => member.groupId === group.id)
    .map(member => [member.id, member.displayName]));

  return <section className="archived-runs" aria-label="任务历史">
    <h3>任务历史</h3>
    {!history.length && <p>没有任务记录。</p>}
    {history.map(run => (
      <UiButton key={run.id} type="button" aria-label={`查看运行 ${run.id}`} onClick={() => onOpen(run)}>
        <strong>{names.get(run.agentMemberId) || "已移除成员"} · {runStatusLabel(run.status)}</strong>
        <small>{new Date(run.createdAt).toLocaleString("zh-CN")}</small>
        <code>{run.id}</code>
      </UiButton>
    ))}
  </section>;
}
