import assert from "node:assert/strict"
import { test } from "vitest"
import { loadIndex, checkCases } from "./business-index.mjs"

const cases = [
  { key: "R001", file: "src-tauri/src/a.rs", name: "module::reads" },
  { key: "W001", file: "src-tauri/src/windows.rs", name: "windows::opens" },
  { key: "V001", file: "src/a.test.ts", name: "summary counts deliveries" },
]

function check({ rust = "test module::reads ... ok", platform = "linux",
  file = "src/a.test.ts", status = "passed", name = cases[2].name, extra = [] } = {}) {
  return checkCases(cases, rust, [
    { name: file, assertionResults: [{ fullName: name, status }] }, ...extra,
  ], platform)
}

test("indexes all baseline anchors and distinguishes source review from named tests", () => {
  const index = loadIndex()
  assert.equal(index.rules.size, 392)
  assert.ok(index.rules.get("BR-353").keys.some((key) => key.startsWith("W")))
  assert.deepEqual(index.rules.get("BR-275").keys, [])
  assert.ok(index.rules.get("BR-275").files.includes("src/api.ts"))
  for (const rule of ["BR-275", "BR-353", "BR-363", "BR-364", "BR-365", "BR-366"]) {
    assert.ok(index.rules.get(rule).files.includes("scripts/ci/desktop-startup.mjs"), rule)
  }
})

test("Rust test from another module, skipped tests and duplicate output cannot replace the required run", () => {
  for (const rust of [
    "test other::reads ... ok",
    "test module::reads ... ignored",
    "test module::reads ... ok\ntest module::reads ... ok",
    "test module::reads ... ok\ntest module::reads ... FAILED",
  ]) assert.throws(() => check({ rust }), /module::reads/)
})

test("Windows-only tests must run on Windows and are reported separately elsewhere", () => {
  assert.deepEqual(check(), { rust: 1, vitest: 1, otherPlatform: 1 })
  assert.throws(() => check({ platform: "win32" }), /windows::opens/)
  assert.deepEqual(check({ rust: "test module::reads ... ok\ntest isolation::separate ... ignored" }),
    { rust: 1, vitest: 1, otherPlatform: 1 })
  const rust = "test module::reads ... ok\r\ntest windows::opens ... ok\r\n"
  assert.deepEqual(check({ platform: "win32", rust }), { rust: 2, vitest: 1, otherPlatform: 0 })
})

test("Vitest requires one passing assertion from the expected file and full suite name", () => {
  for (const changed of [
    { file: "other/src/a.test.ts" }, { name: "other counts deliveries" }, { status: "pending" },
    { status: "failed" }, { extra: [{ name: "src/a.test.ts", assertionResults: [
      { fullName: cases[2].name, status: "passed" },
    ] }] },
  ]) assert.throws(() => check(changed), /summary counts deliveries/)
})
