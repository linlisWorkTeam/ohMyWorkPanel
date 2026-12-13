import { alertNames, type AlertReport } from "../observability/alerts";

type Metric = keyof typeof alertNames;
export type Alarm = { metric: Metric; read: boolean; visible: boolean };

export function updateAlarms(previous: Alarm[], sample: AlertReport | null): Alarm[] {
  const tracked = new Map(previous.map(a => [a.metric, a]));
  const missing = new Set(sample?.missing);
  if (!sample || sample.knownTokens === null || sample.unknownRuns > 0) missing.add("tokens");
  if (!sample || sample.knownUsdMicros === null || sample.incompleteCosts > 0) missing.add("usdMicros");

  const result: Alarm[] = [];
  for (const metric of Object.keys(alertNames) as Metric[]) {
    const prev = tracked.get(metric);
    if (sample?.active.includes(metric)) {
      result.push({ metric, read: prev?.read ?? false, visible: true });
    } else if (prev && (!sample || missing.has(metric))) {
      // Losing the sample hides the warning but cannot rearm it.
      result.push({ ...prev, visible: false });
    }
  }
  return result;
}
