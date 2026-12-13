import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ButtonGroup, Modal, UiButton } from "../components/ui";

export function InterruptedChatRetry({ onRetry }: { onRetry: () => Promise<void> }) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const pending = useRef(false);
  const close = () => { if (!pending.current) setOpen(false); };
  const retry = async () => {
    if (pending.current) return;
    pending.current = true;
    setBusy(true);
    try {
      await onRetry();
    } finally {
      pending.current = false;
      setBusy(false);
      setOpen(false);
    }
  };
  return <>
    <UiButton type="button" onClick={() => setOpen(true)}>重试中断任务</UiButton>
    {open && createPortal(<Modal title="重试中断任务" onClose={close}>
      <p>上次输出会保留。重试将用原指令新建一次执行，可能重复已完成的操作。</p>
      <ButtonGroup>
        <UiButton type="button" disabled={busy} onClick={close}>取消重试</UiButton>
        <UiButton type="button" variant="primary" disabled={busy} onClick={retry}>确认新建执行</UiButton>
      </ButtonGroup>
    </Modal>, document.body)}
  </>;
}
