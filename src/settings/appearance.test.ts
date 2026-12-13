import { describe, expect, it } from "vitest";
import { readAppearance } from "./appearance";

describe("BR-373 appearance preferences", () => {
  it("keeps explicit choices and groups legacy palettes by brightness", () => {
    for (const key of ["atlas", "moss", "minimal", "light"]) expect(readAppearance(key)).toBe("light");
    for (const key of ["cyberpunk", "industrial", "forge", "noir", "dark"]) expect(readAppearance(key)).toBe("dark");
  });
  it("uses the system for unset or unknown preferences", () => {
    for (const key of [null, "system", "", " light", "constructor", "Dark"]) expect(readAppearance(key)).toBe("system");
  });
});
