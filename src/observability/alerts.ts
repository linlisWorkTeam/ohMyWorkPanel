export const labels = {
  cpu: "CPU 使用率（%）",
  memory: "内存使用率（%）",
  disk: "数据盘使用率（%）",
  networkMib: "单向网络（MiB/s）",
  tokens: "Token 数量",
  usdMicros: "估算费用（美元）",
};
export type LimitKey = keyof typeof labels;
export type Limits = Record<LimitKey, number>;
export type LimitEdit = { expected: Limits; limits: Limits };
export type Fields = Record<LimitKey, string>;
export const keys = Object.keys(labels) as LimitKey[];
export const alertNames = {
  cpu: "CPU", memory: "内存", disk: "数据盘", received: "网络接收", sent: "网络发送",
  tokens: "Token", usdMicros: "估算费用",
};
export type AlertReport = {
  limits: Limits;
  active: (keyof typeof alertNames)[];
  missing: (keyof typeof alertNames)[];
  knownTokens: number | null;
  unknownRuns: number;
  knownUsdMicros: number | null;
  incompleteCosts: number;
};

export function fields(limits: Limits): Fields {
  return Object.fromEntries(keys.map(key => [key, key === "usdMicros"
    ? (limits[key] / 1_000_000).toFixed(6) : String(limits[key])])) as Fields;
}

export function parseLimits(draft: Fields): Limits | null {
  const result = {} as Limits;
  for (const key of keys) {
    const v = draft[key].trim();
    if (key === "usdMicros") {
      if (!/^\d{1,7}(?:\.\d{1,6})?$/.test(v)) return null;
      const [whole, part = ""] = v.split(".");
      result[key] = Number(whole) * 1_000_000 + Number(part.padEnd(6, "0"));
    } else {
      if (!/^\d+$/.test(v)) return null;
      result[key] = Number(v);
    }
    const max = key === "tokens" || key === "usdMicros" ? 1e12 : key === "networkMib" ? 1e6 : 100;
    if (result[key] < 1 || result[key] > max) return null;
  }
  return result;
}
