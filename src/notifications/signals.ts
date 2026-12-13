import type { Alarm } from "./alarms";
import type { InboxItem } from "./inbox";

// The two feeds have independent initial loads. A failed read never replaces
// either baseline. Keep at most three inbox pages of opaque identifiers.
export function createSignals(notify: () => void, now = () => performance.now()) {
  const seen = new Set<string>();
  let loaded = false;
  let metrics: Set<string> | undefined;
  let last = -Infinity;
  function pulse() {
    const at = now();
    if (at - last < 500) return;
    last = at;
    notify();
  }

  function tasks(items: Pick<InboxItem, "read" | "id">[]) {
    const fresh = loaded && items.some(item => !item.read && !seen.has(item.id));
    loaded = true;
    for (const item of items) {
      seen.delete(item.id);
      seen.add(item.id);
    }
    while (seen.size > 300) seen.delete(seen.values().next().value!);
    if (fresh) pulse();
  }

  function resources(alarms: Alarm[]) {
    const previous = metrics;
    // Unknown samples retain hidden entries until actual recovery.
    metrics = new Set(alarms.map(a => a.metric));
    if (previous && alarms.some(a => a.visible && !a.read && !previous.has(a.metric))) pulse();
  }

  return { tasks, resources };
}
