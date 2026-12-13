import { useEffect, useLayoutEffect, useRef } from "react";
import { assertDraftTargets, decodeDraft, encodeDraft, pinDraft, type Draft } from "../chat/draftTargets";
import type { Member } from "../types";

const DRAFT_PREFIX = "lp.composer.";

// Unscoped desktop drafts stay local. A shared browser must not recover a
// previous account's text when both accounts can access the same project.
export function composerDraftKey(groupId: string | undefined, web: boolean, viewerId: string | undefined) {
  if (!groupId || !web) return groupId;
  return viewerId ? JSON.stringify([viewerId, groupId]) : undefined;
}

export function clearComposerDraft(key: string | undefined) {
  if (!key) return;
  try {
    localStorage.removeItem(DRAFT_PREFIX + key);
  } catch {
    // Storage may be disabled. The in-memory editor still clears.
  }
}

export function useComposerDraft(
  key: string | undefined, value: string, setValue: (v: string) => void, members: Member[], persist = true,
) {
  const last = useRef<{ key?: string; draft: Draft } | null>(null);

  useLayoutEffect(() => {
    if (last.current?.key !== key || !last.current) {
      let raw = "";
      if (key && persist) {
        try {
          raw = localStorage.getItem(DRAFT_PREFIX + key) ?? "";
        } catch {
          // The in-memory draft still works without storage.
        }
      }
      const saved = decodeDraft(raw);
      const draft = saved.targets.length ? saved : pinDraft(saved.text, members);
      last.current = { key, draft };
      setValue(draft.text);
    } else if (last.current.draft.text !== value) {
      last.current.draft = pinDraft(value, members, last.current.draft);
    }
    // A roster-only refresh must never change the previously selected IDs.
  }, [key, members, persist, setValue, value]);

  useEffect(() => {
    if (!key || !persist) return;
    const timer = window.setTimeout(() => {
      if (last.current?.key !== key) return;
      try {
        localStorage.setItem(DRAFT_PREFIX + key, encodeDraft(last.current.draft));
      } catch {
        // Storage may be unavailable.
      }
    }, 350);
    return () => window.clearTimeout(timer);
  }, [key, value, persist]);

  return () => {
    const saved = last.current;
    if (!saved || saved.key !== key || saved.draft.text !== value) throw new Error("正在切换草稿，请稍后再发送。");
    assertDraftTargets(saved.draft, members);
  };
}
