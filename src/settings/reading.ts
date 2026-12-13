export type Reading = {
  size: "small" | "regular" | "large";
  density: "comfortable" | "compact";
};

export function parseReading(raw: string | null): Reading {
  const defaults: Reading = { size: "regular", density: "comfortable" };
  if (!raw) return defaults;
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return defaults;
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return defaults;
  const { size, density } = parsed as Record<string, unknown>;
  return {
    size: size === "small" || size === "large" ? size : defaults.size,
    density: density === "compact" ? density : defaults.density,
  };
}
