import { afterEach, expect, it, vi } from "vitest";
import { emit } from "@tauri-apps/api/event";
import { signalDesktop } from "./system";

vi.mock("@tauri-apps/api/event", () => ({ emit: vi.fn() }));
afterEach(() => { vi.unstubAllGlobals(); vi.clearAllMocks(); });

it("web never requests a native notification and the desktop sends no data", async () => {
  const browser = vi.fn();
  vi.stubGlobal("window", { Notification: browser });
  await signalDesktop();
  expect(browser).not.toHaveBeenCalled();
  expect(emit).not.toHaveBeenCalled();
  vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
  vi.mocked(emit).mockRejectedValueOnce(new Error("unavailable"));
  await signalDesktop();
  expect(emit).toHaveBeenCalledExactlyOnceWith("inbox-signal", null);
});
