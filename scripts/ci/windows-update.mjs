// The Linux gate cannot compile the NSIS companion or exercise Windows file sharing.
import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { checkCases, loadIndex } from "./business-index.mjs"

assert.equal(process.platform, "win32", "Windows update tests require a Windows runner")
const scope = "operations::update::supervisor::tests::"
const required = [...loadIndex().tests.values()].filter((test) => test.key.startsWith("W"))
assert.ok(required.length > 0 && required.every((test) => test.name.startsWith(scope)))

const output = execFileSync("cargo", [
  "test", "--locked", "--no-default-features", "--lib", scope, "--", "--color", "never",
], {
  cwd: new URL("../../src-tauri/", import.meta.url),
  encoding: "utf8",
  stdio: ["ignore", "pipe", "inherit"],
})
process.stdout.write(output)
assert.match(output, /^test result: ok\. [1-9]\d* passed; 0 failed; 0 ignored;/m)
checkCases(required, output, [], process.platform)
