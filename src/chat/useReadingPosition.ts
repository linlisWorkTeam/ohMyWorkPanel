import { useLayoutEffect, useRef, useState, type SyntheticEvent } from "react";

// A tab change unmounts the transcript. Keep the current group's position in
// memory only, and don't apply it to another group, even on a delayed refresh.
export function useReadingPosition(scope: string | undefined, lastId: string | undefined, text: string | undefined, sentByMe: boolean) {
  const node = useRef<HTMLDivElement>(null);
  const reading = useRef<{ scope: string; top: number } | null>(null);
  const previous = useRef(lastId);
  const [unread, setUnread] = useState(false);
  // Restore expanded messages before applying scrollTop. A collapsed document
  // would clamp the saved position to the wrong line when returning from a tab.
  const [opened, setOpened] = useState<{ scope: string; ids: Set<string> }>();
  const reply = (id: string) => ({
    open: !!scope && opened?.scope === scope && opened.ids.has(id),
    onToggle(event: SyntheticEvent<HTMLDetailsElement>) {
      if (!scope || event.target !== event.currentTarget) return;
      const open = event.currentTarget.open;
      setOpened(before => {
        const ids = before?.scope === scope ? before.ids : new Set<string>();
        if (ids.has(id) === open) return before;
        const next = new Set(ids);
        if (open) next.add(id);
        else next.delete(id);
        return { scope, ids: next };
      });
    },
  });
  const latest = () => {
    reading.current = null;
    setUnread(false);
    if (node.current) node.current.scrollTop = node.current.scrollHeight;
  };

  useLayoutEffect(() => {
    const el = node.current;
    if (!scope || !el) return;
    if (reading.current?.scope === scope) el.scrollTop = reading.current.top;
    else latest();
    // Follow the bottom edge on rotation and when opening a sidebar, unless
    // the user was reading earlier messages.
    const resize = new ResizeObserver(() => {
      if (!reading.current) el.scrollTop = el.scrollHeight;
    });
    resize.observe(el);
    return () => resize.disconnect();
  }, [scope]);

  useLayoutEffect(() => {
    if (!scope || !node.current) return;
    if (sentByMe && previous.current !== lastId) latest();
    else if (!reading.current) node.current.scrollTop = node.current.scrollHeight;
    else if (previous.current !== lastId) setUnread(true);
    previous.current = lastId;
  }, [scope, lastId, text, sentByMe]);

  const onScroll = () => {
    const el = node.current;
    if (!scope || !el) return;
    if (el.scrollHeight - el.scrollTop - el.clientHeight < 40) {
      reading.current = null;
      setUnread(false);
    } else {
      reading.current = { scope, top: el.scrollTop };
    }
  };
  return { node, onScroll, unread, latest, reply };
}
