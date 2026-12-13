import { emit } from "@tauri-apps/api/event";

export async function signalDesktop() {
  if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return;
  try {
    await emit("inbox-signal", null);
  } catch {
    // A missing desktop bridge must not interrupt inbox updates.
  }
}
