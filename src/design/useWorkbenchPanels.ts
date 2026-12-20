import { useEffect, useRef, useState } from "react";

type Drawer = "groups" | "context";
type Tab = "members" | "queue" | "details";

export function useWorkbenchPanels(view: string, collapsed: boolean, toggle?: () => void) {
  const [phone, setPhone] = useState(false);
  const [drawer, setDrawer] = useState<Drawer | null>(null);
  const [rightTab, setRightTab] = useState<Tab>("members");
  const [noRight, setNoRight] = useState(false);
  const [searchFocus, setSearchFocus] = useState(0);
  const returnTo = useRef<HTMLElement | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const open = (next: Drawer) => {
    if (!drawer) returnTo.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setDrawer(next);
  };
  const close = () => setDrawer(null);
  const reveal = (tab: Tab) => {
    setRightTab(tab);
    setNoRight(false);
    if (phone || window.innerWidth <= 1020) open("context");
  };

  useEffect(() => {
    if (!drawer) {
      returnTo.current?.focus({ preventScroll: true });
      returnTo.current = null;
      return;
    }
    const panel = root.current?.querySelector<HTMLElement>("aside.open");
    panel?.querySelector<HTMLElement>(drawer === "groups" ? ".search input" : ".rightTabs .active")?.focus();
    const resize = () => {
      if (phone ? window.innerWidth <= 720 : window.innerWidth > (drawer === "groups" ? 720 : 1020)) close();
    };
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, [drawer, phone]);

  useEffect(() => {
    close();
  }, [view, phone]);

  useEffect(() => {
    function keydown(event: KeyboardEvent) {
      // A dialog opened from the drawer owns Escape until it closes.
      if (document.querySelector("dialog[open], .ui-modal, .modal-backdrop")) return;
      if (event.key === "Escape") {
        if (drawer) close();
        else if (phone) setPhone(false);
      }
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        if (phone || window.innerWidth <= 720) {
          if (!drawer) returnTo.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
          setDrawer("groups");
        } else {
          // Ctrl+K transfers focus to search. Returning to the drawer's opener
          // here would steal focus again after the search input mounted.
          returnTo.current = null;
          close();
          if (collapsed) toggle?.();
        }
        setSearchFocus(n => n + 1);
      }
    }
    window.addEventListener("keydown", keydown);
    return () => window.removeEventListener("keydown", keydown);
  }, [collapsed, drawer, phone, toggle]);

  return {
    phone, setPhone, drawer, open, close, noRight, setNoRight, rightTab, setRightTab,
    root, searchFocus, reveal,
  };
}
