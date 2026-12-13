import { afterEach, expect, it, vi } from "vitest";
import { createChime } from "./chime";

afterEach(() => vi.unstubAllGlobals());

it("creates sound only after activation, closes once and never queues suspended alerts", () => {
  const starts: number[] = [];
  const stops: number[] = [];
  const resume = vi.fn(async () => {});
  const close = vi.fn(async () => {});
  const gain = { setValueAtTime() {}, exponentialRampToValueAtTime() {} };
  let opened = 0;
  const ctx = {
    currentTime: 7, state: "suspended", resume, close, destination: {},
    createGain: () => ({ gain, connect() {} }),
    createOscillator: () => ({ frequency: gain, connect() {},
      start: (at: number) => starts.push(at), stop: (at: number) => stops.push(at) }),
  };
  vi.stubGlobal("window", { AudioContext: class { constructor() { opened++; return ctx; } } });
  const chime = createChime();
  chime.play();
  expect(opened).toBe(0);
  chime.unlock();
  chime.play();
  expect(resume).toHaveBeenCalledTimes(1);
  expect(starts).toEqual([]);
  ctx.state = "running";
  chime.unlock();
  expect(starts).toEqual([]);
  chime.play();
  expect(opened).toBe(1);
  expect(starts).toEqual([7, 7.14]);
  expect(stops).toHaveLength(2);
  expect(stops.every((at, i) => at > starts[i] && at < 7.5)).toBe(true);
  chime.dispose();
  chime.dispose();
  chime.unlock();
  chime.play();
  expect(close).toHaveBeenCalledTimes(1);
  expect(opened).toBe(1);
  expect(starts).toHaveLength(2);
});

it("missing or denied audio does not block notifications", () => {
  for (const AudioContext of [undefined, class { constructor() { throw new Error("denied"); } }]) {
    vi.stubGlobal("window", { AudioContext });
    const chime = createChime();
    chime.unlock();
    chime.play();
    chime.dispose();
  }
});
