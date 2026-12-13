import { lazy, Suspense, useState } from "react";
import { createPortal } from "react-dom";
import { Modal, UiButton } from "../components/ui";
import { activeRequests, canDecide } from "./queueAccess";
import { useAgentGitActions } from "./useAgentGitActions";
import { RunControls, runPhase } from "./RunControls";
import type { QueueProps } from "./QueuePanel";
import "./queuePanel.css";

const loadPanel = () => import("./QueuePanel").catch(() => ({
  default: () => <p role="alert">无法加载队列，请刷新页面。</p>,
}));
const QueuePanel = lazy(loadPanel);

export function QueueBar(props: QueueProps) {
  const [open, setOpen] = useState(false);
  const { pending, waiting, running, gitActivity } = props.queue;
  const git = useAgentGitActions(props.state?.group, gitActivity, props.viewerId, props.manager);
  const actions = git?.view?.items ?? [];
  const requests = activeRequests(props.state);
  const manual = requests.filter(item => item.status === "manual").length;
  const holding = requests.some(item => item.status !== "manual" && item.waitMode === "hold");
  const openPanel = () => {
    if (git && !git.busy) void git.update();
    setOpen(true);
  };
  const agent = props.members.find(member => member.id === running?.agentMemberId);
  return (
    <section className="queue-bar" aria-label="群任务队列">
      <div role="status">
        {running && <span>{agent?.displayName ?? "Agent"} · {runPhase(running, props.state)} · </span>}
        {pending.length > 0 && <><strong>队列已暂停</strong> · {pending.length} 项待处理 · </>}
        {pending.some(item => item.conflictKeywords?.length) && <strong>规则冲突 · </strong>}
        {manual > 0 && <strong>跨群协作待处理 · {manual} 项 · </strong>}
        {requests.length > manual && <span>跨群协作等待中 · {holding ? "保留执行位" : "已让位"} · </span>}
        {(!!waiting.length || !git) && <span>{waiting.length} 项等待执行{git ? " · " : ""}</span>}
        {git && (git.error ? <strong>Git 状态待刷新</strong>
          : actions.some(item => item.status === "awaitingApproval") ? <strong>Git 操作待审批</strong>
          : actions.some(item => item.status === "failed") ? <strong>Git 操作待处理</strong>
          : actions.some(item => item.status === "running") ? "Git 操作执行中"
          : actions.some(item => item.status === "queued") ? "Git 操作排队中"
          : "Git 操作记录")}
      </div>
      <UiButton onPointerEnter={loadPanel} onFocus={loadPanel} onClick={openPanel}>管理队列</UiButton>
      {!open && running?.warningId && (
        <RunControls key={running.runId} task={running} state={props.state} warningOnly
          allowed={canDecide(running, props.viewerId, props.manager)} onAction={props.onAction} />
      )}
      {open && createPortal(
        <Modal title="任务队列" onClose={() => setOpen(false)}>
          <Suspense fallback={<p role="status">正在加载队列…</p>}>
            <QueuePanel {...props} git={git} />
          </Suspense>
        </Modal>, document.body,
      )}
    </section>
  );
}
