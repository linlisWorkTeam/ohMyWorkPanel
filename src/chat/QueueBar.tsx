import { lazy, Suspense, useState } from "react";
import { createPortal } from "react-dom";
import { Modal, UiButton } from "../components/ui";
import { canDecide } from "./queueAccess";
import { RunControls, runPhase } from "./RunControls";
import type { QueueProps } from "./QueuePanel";
import "./queuePanel.css";

const loadPanel = () => import("./QueuePanel").catch(() => ({
  default: () => <p role="alert">无法加载队列，请刷新页面。</p>,
}));
const QueuePanel = lazy(loadPanel);

export function QueueBar(props: QueueProps) {
  const [open, setOpen] = useState(false);
  const { pending, waiting, running } = props.queue;
  const agent = props.members.find(member => member.id === running?.agentMemberId);
  return (
    <section className="queue-bar" aria-label="群任务队列">
      <div role="status">
        {running && <span>{agent?.displayName ?? "Agent"} · {runPhase(running, props.state)} · </span>}
        {pending.length > 0 && <><strong>队列已暂停</strong> · {pending.length} 项待处理 · </>}
        {pending.some(item => item.conflictKeywords?.length) && <strong>规则冲突 · </strong>}
        {waiting.length} 项等待执行
      </div>
      <UiButton onPointerEnter={loadPanel} onFocus={loadPanel} onClick={() => setOpen(true)}>管理队列</UiButton>
      {!open && running?.warningId && (
        <RunControls key={running.runId} task={running} state={props.state} warningOnly
          allowed={canDecide(running, props.viewerId, props.manager)} onAction={props.onAction} />
      )}
      {open && createPortal(
        <Modal title="任务队列" onClose={() => setOpen(false)}>
          <Suspense fallback={<p role="status">正在加载队列…</p>}>
            <QueuePanel {...props} />
          </Suspense>
        </Modal>, document.body,
      )}
    </section>
  );
}
