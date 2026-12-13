// Only the test harness contains the scripted mock transport. Always build
// from this checkout and ask Cargo for its executable instead of guessing a
// glob in a cache that may contain older tests.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export function scriptedServer() {
  const cwd = resolve(dirname(fileURLToPath(import.meta.url)), "../../src-tauri");
  const build = spawnSync("cargo", [
    "test", "--no-run", "--locked", "--lib", "--no-default-features",
    "--message-format=json-render-diagnostics",
  ], { cwd, encoding: "utf8", windowsHide: true, stdio: ["ignore", "pipe", "inherit"], maxBuffer: 16 * 1024 * 1024 });
  if (build.error) throw build.error;
  assert.equal(build.status, 0, "Could not build the scripted test server");
  const executables = build.stdout.trim().split("\n").map(line => JSON.parse(line))
    .filter(row => row.reason === "compiler-artifact" && row.profile.test &&
      row.target.name === "ohmyworkpanel_lib" && row.executable);
  assert.equal(executables.length, 1);
  return executables[0].executable;
}
