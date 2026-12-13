import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { installOffer, packageOrigin, watchUpdates } from "./updateDiscovery";

const next = { enabled: true, hasUpdate: true, currentVersion: "1", latestVersion: "2" };
beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); });

it("does not check on web, and only suppresses the exact ignored version on desktop", async () => {
  const show = vi.fn();
  const check = vi.fn().mockResolvedValueOnce(next).mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValueOnce({ ...next, enabled: false, latestVersion: "3" })
    .mockResolvedValueOnce({ ...next, latestVersion: "3" });
  const get = (key: string) => key === "updateIgnored" ? "2" : " ";
  watchUpdates(false, check, show, get);
  await vi.advanceTimersByTimeAsync(3_600_000);
  const stop = watchUpdates(true, check, show, get);
  await vi.advanceTimersByTimeAsync(2499);
  expect(check).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1);
  expect(check).toHaveBeenCalledExactlyOnceWith(undefined);
  await vi.advanceTimersByTimeAsync(7_200_000);
  expect(show).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(3_600_000);
  expect(show).toHaveBeenCalledExactlyOnceWith({ ...next, latestVersion: "3" });
  stop?.();
});

it("never overlaps and discards responses after unmount or a change of source", async () => {
  for (const unmount of [true, false]) {
    let source = "https://updates.invalid/release";
    let finish!: (value: typeof next) => void;
    const check = vi.fn(() => new Promise<typeof next>(done => { finish = done; }));
    const show = vi.fn();
    const stop = watchUpdates(true, check, show, key => key === "updateManifestUrl" ? source : null);
    await vi.advanceTimersByTimeAsync(7_200_000);
    expect(check).toHaveBeenCalledExactlyOnceWith(source);
    if (unmount) stop?.();
    else source = "";
    finish(next);
    await vi.advanceTimersByTimeAsync(1);
    expect(show).not.toHaveBeenCalled();
    stop?.();
    expect(vi.getTimerCount()).toBe(0);
  }
});

it("only hands the confirmed verified package to the installer", async () => {
  const offer = { ...next, downloadUrl: "https://updates.invalid/package.exe?key=private", sha256: "a".repeat(64) };
  const downloadUpdate = vi.fn().mockRejectedValueOnce(new Error("network")).mockResolvedValueOnce("")
    .mockResolvedValueOnce("verified");
  const exitAndInstall = vi.fn().mockResolvedValue(undefined);
  const bridge = { downloadUpdate, exitAndInstall };
  expect(packageOrigin(offer)).toBe("https://updates.invalid");
  for (const invalid of [{ hasUpdate: false }, { sha256: null }, { sha256: "a" },
    { downloadUrl: "http://other.invalid/file.exe" }, { downloadUrl: "https://user:private@example.org/" }]) {
    await expect(installOffer({ ...offer, ...invalid }, bridge)).rejects.toThrow();
  }
  expect(downloadUpdate).not.toHaveBeenCalled();
  await expect(installOffer(offer, bridge)).rejects.toThrow("network");
  await expect(installOffer(offer, bridge)).rejects.toThrow("missing package");
  expect(exitAndInstall).not.toHaveBeenCalled();
  await installOffer(offer, bridge);
  expect(downloadUpdate).toHaveBeenLastCalledWith(offer.downloadUrl, offer.sha256);
  expect(exitAndInstall).toHaveBeenCalledExactlyOnceWith("verified");
});
