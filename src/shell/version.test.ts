import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

describe("v2.2.0-rc.1 version lock", () => {
  it("package, Tauri and cargo are 2.2.0-rc.1", () => {
    const pkg = JSON.parse(readFileSync(resolve("package.json"), "utf8"));
    const cargo = readFileSync(resolve("src-tauri/Cargo.toml"), "utf8");
    expect(pkg.version).toBe("2.2.0-rc.1");
    const tauri = JSON.parse(readFileSync(resolve("src-tauri/tauri.conf.json"), "utf8"));
    expect(tauri.version).toBe(pkg.version);
    expect(cargo.split(/\r?\n/).find(line => line.startsWith("version = "))).toBe(`version = "${pkg.version}"`);
  });
});
