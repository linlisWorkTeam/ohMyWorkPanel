import { expect, it } from "vitest";
import { fields, parseLimits } from "./alerts";

it("round trips a microdollar and rejects rounding, zero and excessive limits", () => {
  const original = { cpu: 99, memory: 1, disk: 100, networkMib: 100, tokens: 1e12, usdMicros: 1 };
  const draft = fields(original);
  expect(draft.usdMicros).toBe("0.000001");
  expect(parseLimits(draft)).toEqual(original);
  for (const usdMicros of ["1e-6", "0", "0.0000001", "1000000.01", "NaN", "-1"]) {
    expect(parseLimits({ ...draft, usdMicros })).toBeNull();
  }
  for (const cpu of ["", "101", "1.5", "0"]) expect(parseLimits({ ...draft, cpu })).toBeNull();
});
