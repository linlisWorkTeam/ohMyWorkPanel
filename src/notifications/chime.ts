export function createChime(): { unlock(): void; play(): void; dispose(): void } {
  let ctx: AudioContext | null = null;
  let disposed = false;

  function unlock(): void {
    if (disposed) return;
    try {
      ctx ??= new window.AudioContext();
      if (ctx.state === "suspended") void ctx.resume().catch(() => {});
    } catch {
      // The inbox remains available if the WebView denies audio.
    }
  }

  function tone(c: AudioContext, start: number, freq: number, dur: number, peak: number): void {
    const osc = c.createOscillator();
    const gain = c.createGain();
    osc.type = "sine";
    osc.frequency.setValueAtTime(freq, start);
    gain.gain.setValueAtTime(0.0001, start);
    gain.gain.exponentialRampToValueAtTime(peak, start + 0.015);
    gain.gain.exponentialRampToValueAtTime(0.0001, start + dur);
    osc.connect(gain);
    gain.connect(c.destination);
    osc.start(start);
    osc.stop(start + dur + 0.02);
    osc.onended = () => {
      try {
        osc.disconnect();
        gain.disconnect();
      } catch {
        // Audio nodes can already be detached when the context closes.
      }
    };
  }

  function play(): void {
    if (disposed) return;
    const c = ctx;
    if (!c || c.state !== "running") return;
    try {
      const now = c.currentTime;
      tone(c, now, 880, 0.13, 0.08);
      tone(c, now + 0.14, 1174.66, 0.16, 0.07);
    } catch {
      // A denied tone must not suppress visual notifications.
    }
  }

  function dispose(): void {
    if (disposed) return;
    disposed = true;
    const c = ctx;
    ctx = null;
    if (!c) return;
    try {
      c.close().catch(() => {});
    } catch {
      // Closing the context is best effort during WebView shutdown.
    }
  }

  return { unlock, play, dispose };
}
