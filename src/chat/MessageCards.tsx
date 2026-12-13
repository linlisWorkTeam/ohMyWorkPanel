import { lazy, Suspense, useState } from "react";
import { createPortal } from "react-dom";
import { Modal } from "../components/ui";
import type { CardProps } from "./Collaboration";
import "./collaboration.css";

const load = () => import("./Collaboration");
const Context = lazy(() => load().then(m => ({ default: m.MessageContext })).catch(() => ({
  default: () => <p role="alert">无法加载消息卡片，请刷新页面重试。</p>,
})));
const Guide = lazy(() => load().then(m => ({ default: m.CollaborationGuide })).catch(() => ({
  default: () => <p role="alert">无法加载协作指南，请刷新页面重试。</p>,
})));

export function MessageCards(props: CardProps) {
  const { state, message } = props;
  if (!state || state.group.id !== message.groupId) return null;
  const { handoffs, collaborations } = state;
  if (!(Array.isArray(handoffs) && handoffs.some(h => h?.sourceMessageId === message.id && h.sourceMemberId === message.senderMemberId))
    && !(Array.isArray(collaborations) && collaborations.some(c => c?.messageId === message.id))) return null;
  return <Suspense fallback={null}><Context {...props} /></Suspense>;
}

export function CollaborationHelp() {
  const [open, setOpen] = useState(false);
  return <>
    <button className="collab-help" type="button" aria-haspopup="dialog" onClick={() => setOpen(true)}>跨群协作</button>
    {open && createPortal(
      <Modal title="跨群协作指南" onClose={() => setOpen(false)}>
        <Suspense fallback={<p>正在加载…</p>}><Guide /></Suspense>
      </Modal>, document.body,
    )}
  </>;
}
