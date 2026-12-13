import type { UpdateCheckResult } from "../types";

export function availableUpdate(result: UpdateCheckResult) {
  return !!(result.enabled && !result.error && result.hasUpdate && result.latestVersion?.trim());
}

export function watchUpdates(
  desktop: boolean,
  check: (url?: string) => Promise<UpdateCheckResult>,
  show: (result: UpdateCheckResult) => void,
  preference: (name: string) => string | null,
) {
  if (!desktop) return;
  let stopped = false;
  let busy = false;
  async function poll() {
    if (busy || stopped) return;
    busy = true;
    try {
      const source = preference("updateManifestUrl")?.trim() || undefined;
      const next = await check(source);
      if (!stopped && availableUpdate(next) && source === (preference("updateManifestUrl")?.trim() || undefined)
        && preference("updateIgnored") !== next.latestVersion) show(next);
    } catch {
      // Startup remains usable offline. A manual check reports errors.
    } finally {
      busy = false;
    }
  }
  const initial = setTimeout(poll, 2500);
  const hourly = setInterval(poll, 3_600_000);
  return () => {
    stopped = true;
    clearTimeout(initial);
    clearInterval(hourly);
  };
}

export function packageOrigin(offer: UpdateCheckResult) {
  if (!availableUpdate(offer) || !offer.downloadUrl || !/^[a-f0-9]{64}$/i.test(offer.sha256 ?? "")) return null;
  try {
    const url = new URL(offer.downloadUrl);
    if (url.username || url.password || url.hash) return null;
    if (url.protocol === "https:" ||
        (url.protocol === "http:" && ["localhost", "127.0.0.1", "[::1]"].includes(url.hostname))) return url.origin;
  } catch {
    return null;
  }
  return null;
}

type Installer = {
  downloadUpdate: (url: string, hash: string) => Promise<string>;
  exitAndInstall: (path: string) => Promise<void>;
};

export async function installOffer(offer: UpdateCheckResult, bridge: Installer) {
  if (!packageOrigin(offer) || !offer.downloadUrl || !offer.sha256) throw new Error("invalid offer");
  const path = await bridge.downloadUpdate(offer.downloadUrl, offer.sha256);
  if (!path?.trim()) throw new Error("missing package");
  await bridge.exitAndInstall(path);
}
