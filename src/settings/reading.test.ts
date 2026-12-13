import { expect, it } from "vitest";
import { parseReading } from "./reading";

it("uses safe reading defaults for malformed or unsupported device settings", () => {
  for (const raw of ["", null, "{", "true", "[]", "null", '{"size":12,"density":"constructor"}']) {
    expect(parseReading(raw)).toEqual({ size: "regular", density: "comfortable" });
  }
});

it("migrates reading preferences independently", () => {
  expect(parseReading('{"size":"large","density":false}')).toEqual({ size: "large", density: "comfortable" });
  expect(parseReading('{"size":"small","density":"compact","debug":1}')).toEqual({ size: "small", density: "compact" });
});
