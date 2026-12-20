import { useEffect, useId, useRef, type ReactNode } from "react";

import { IconButton } from "./Icon";

export type ModalProps = {
  title: string;
  children: ReactNode;
  onClose: () => void;
  closeLabel?: string;
};

export function Modal({ title, children, onClose, closeLabel = "关闭弹窗" }: ModalProps) {
  const titleId = useId();
  const dialogRef = useRef<HTMLElement | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialogRef.current?.focus();
    const onKeyDown = (event: KeyboardEvent) => {
      const panel = dialogRef.current;
      // The topmost dialog owns Tab and Escape, even when launched from another dialog.
      if (!panel || event.defaultPrevented || document.querySelector("dialog[open]") ||
          [...document.querySelectorAll(".ui-modal")].at(-1) !== panel) return;
      if (event.key === "Escape") {
        event.preventDefault();
        onCloseRef.current();
      }
      if (event.key !== "Tab") return;
      const targets = [...panel.querySelectorAll<HTMLElement>(
        "a[href],button,input,select,textarea,[tabindex],summary",
      )].filter(el => el.tabIndex >= 0 && !el.matches(":disabled") && !el.closest("[inert]") && el.getClientRects().length);
      const active = document.activeElement;
      const end = targets.at(-1);
      if (!targets.length || active === panel || !panel.contains(active) ||
          active === (event.shiftKey ? targets[0] : end)) {
        event.preventDefault();
        ((event.shiftKey ? end : targets[0]) ?? panel).focus();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      previousFocus?.focus();
    };
  }, []);

  return (
    <div className="modal-backdrop ui-modal-backdrop">
      <section
        ref={dialogRef}
        className="modal ui-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
      >
        <header className="ui-modal-header">
          <h2 id={titleId}>{title}</h2>
          <IconButton icon="close" className="icon-button ui-modal-close" label={closeLabel} onClick={onClose} />
        </header>
        <div className="ui-modal-body">{children}</div>
      </section>
    </div>
  );
}
