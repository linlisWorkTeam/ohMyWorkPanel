import { expect, it } from "vitest";
import type { AlertReport } from "../observability/alerts";
import { updateAlarms } from "./alarms";

const normal: AlertReport = {
  active: [], missing: [], knownTokens: 1, unknownRuns: 0, knownUsdMicros: 1, incompleteCosts: 0,
  limits: { cpu: 90, memory: 90, disk: 90, networkMib: 100, tokens: 1000, usdMicros: 1_000_000 },
};

it("one alert per metric until an observed recovery, even across a missing sample", () => {
  const high: AlertReport = { ...normal, active: ["disk", "cpu", "disk"] };
  const fresh = updateAlarms([], high);
  expect(fresh.map(a => a.metric)).toEqual(["cpu", "disk"]);
  const read = fresh.map(a => ({ ...a, read: true }));
  expect(updateAlarms(read, high)).toEqual(read);
  const outage = updateAlarms(read, null);
  expect(outage.some(a => a.visible)).toBe(false);
  expect(updateAlarms(outage, high)).toEqual(read);
  const unknown = updateAlarms(read, { ...normal, missing: ["disk"] });
  expect(unknown).toEqual([{ metric: "disk", read: true, visible: false }]);
  expect(updateAlarms(unknown, high)).toEqual([fresh[0], read[1]]);
});

it("partial usage can trigger an alert but cannot establish a recovery", () => {
  const high: AlertReport = { ...normal, active: ["usdMicros", "tokens"], unknownRuns: 3, incompleteCosts: 1 };
  const fresh = updateAlarms([], high);
  expect(fresh).toHaveLength(2);
  const read = fresh.map(a => ({ ...a, read: true }));
  for (const gap of [{ knownTokens: null, knownUsdMicros: null }, { unknownRuns: 1, incompleteCosts: 2 }]) {
    const hidden = updateAlarms(read, { ...normal, ...gap });
    expect(hidden.every(a => !a.visible)).toBe(true);
    expect(updateAlarms(hidden, high)).toEqual(read);
  }
  expect(updateAlarms(updateAlarms(read, normal), high)).toEqual(fresh);
});
