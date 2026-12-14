// Link the historical business baseline to repeatable checks. Scenario scripts
// and human review are navigation only, never inferred from unit-test counts.
import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { readFileSync, readdirSync, statSync } from "node:fs"
import { relative, resolve } from "node:path"
import { fileURLToPath } from "node:url"

const top = fileURLToPath(new URL("../../", import.meta.url))
const base = "docs/reference/business-baseline"
const read = (file) => readFileSync(resolve(top, file), "utf8")
const local = (file) => relative(top, resolve(top, file)).replaceAll("\\", "/")

export function loadIndex() {
  const baseline = new Map()
  for (const file of readdirSync(resolve(top, base)).filter((entry) => /^\d\d-.*\.md$/.test(entry))) {
    for (const [, anchor, id] of read(base + "/" + file).matchAll(/<a id="(br-\d+)"><\/a>(BR-\d+)/g)) {
      assert.equal(anchor, id.toLowerCase())
      assert.ok(!baseline.has(id), id)
      baseline.set(id, file + "#" + anchor)
    }
  }
  const rules = new Map()
  const labels = new Set()
  const tests = new Map()
  const files = new Set()
  const paths = new Set()
  const rustSources = new Map()
  const index = read(base + "/regression.md")
  for (const line of index.split(/\r?\n/)) {
    if (line.startsWith("| [BR-")) {
      const row = line.match(/^\| \[(BR-\d+)\]\(([^)]+)\) \| ([^|]+) \| ([^|]+) \|$/)
      assert.ok(row, line)
      const [, id, link, note, checks] = row
      assert.equal(link, baseline.get(id), id)
      assert.ok(!rules.has(id), id)
      const keys = [...checks.matchAll(/\[([RVW]\d+)\]/g)].map((m) => m[1])
      const sources = [...checks.matchAll(/\]\(\.\.\/\.\.\/\.\.\/([^)]+)\)/g)].map((m) => m[1])
      assert.ok(keys.length || sources.length, id)
      for (const key of keys) labels.add(key)
      for (const source of sources) files.add(source)
      rules.set(id, { note, keys, files: sources })
    }
    if (line.startsWith("[") && line.includes("]: ")) {
      const def = line.match(/^\[([RVW]\d+)\]: \.\.\/\.\.\/\.\.\/(\S+) "([^"]+)"$/)
      assert.ok(def, line)
      const [, key, file, name] = def
      assert.ok(!tests.has(key) && !paths.has(file + "#" + name), key)
      paths.add(file + "#" + name)
      if (key.startsWith("V")) {
        assert.match(file, /^src\/.+\.test\.tsx?$/)
      } else {
        assert.match(file, /^src-tauri\/src\/.+\.rs$/)
        assert.match(name, /^(?:\w+::)+\w+$/)
        assert.equal(key.startsWith("W"), name.startsWith("operations::update::supervisor::"), name)
        assert.equal(local(file), file)
        if (!rustSources.has(file)) rustSources.set(file, read(file))
        assert.ok(rustSources.get(file).includes("fn " + name.split("::").at(-1) + "("), key)
      }
      tests.set(key, { key, file, name })
      files.add(file)
    }
  }
  assert.ok(baseline.size > 0 && tests.size > 0)
  assert.deepEqual(new Set(rules.keys()), new Set(baseline.keys()), "baseline and index differ")
  assert.deepEqual(labels, new Set(tests.keys()), "missing or orphaned test reference")
  for (const file of files) {
    assert.match(file, /^(?:src-tauri\/src|src|scripts\/ci)\//)
    assert.equal(local(file), file)
    assert.ok(statSync(resolve(top, file)).isFile(), file)
  }
  return { rules, tests }
}

function record(results, key, status) {
  results.set(key, results.has(key) ? "duplicate" : status)
}

export function checkCases(cases, rustLog, vitestFiles, platform) {
  const rust = new Map()
  for (const [, name, outcome] of rustLog.matchAll(/^test (\S+) \.\.\. ([^\r\n]+)$/gm)) {
    record(rust, name, outcome)
  }
  const frontend = new Map()
  for (const suite of vitestFiles) {
    for (const result of suite.assertionResults) {
      record(frontend, local(suite.name) + "#" + result.fullName, result.status)
    }
  }
  const checked = { rust: 0, vitest: 0, otherPlatform: 0 }
  for (const { key, file, name } of cases) {
    if (key.startsWith("W") && platform !== "win32") {
      checked.otherPlatform++
    } else if (key.startsWith("V")) {
      assert.equal(frontend.get(file + "#" + name), "passed", key + " " + file + " " + name)
      checked.vitest++
    } else {
      assert.equal(rust.get(name), "ok", key + " " + name)
      checked.rust++
    }
  }
  return checked
}

function main(arg) {
  const { rules, tests } = loadIndex()
  if (arg === "--verify") {
    const report = JSON.parse(read("output/ci/suite.json"))
    const head = execFileSync("git", ["rev-parse", "HEAD"], { cwd: top, encoding: "utf8" }).trim()
    assert.equal(report.commit, head, "run the gate for this commit")
    assert.equal(report.platform, process.platform)
    const vitest = JSON.parse(read("output/ci/vitest.json"))
    assert.ok(vitest.success && vitest.numPassedTests === report.vitest.passed)
    assert.equal(vitest.testResults.length, report.vitest.files)
    const rust = read("output/ci/rust.log")
    assert.ok(rust.includes("test result: ok. " + report.rust.passed + " passed; 0 failed; " +
      report.rust.ignored + " ignored; 0 measured; 0 filtered out;"))
    const checked = checkCases(tests.values(), rust, vitest.testResults, process.platform)
    // Linux isolation tests have separate process-level receipts. A listed
    // case that is ignored still fails the exact result check above.
    console.log({ head, dirtyAtRun: report.dirty, ...checked, suiteIgnored: report.rust.ignored })
    console.log("Named cases only. Scenario scripts and manual checks need separate results.")
    return
  }
  const rule = rules.get(arg)
  assert.ok(rule, "Pass a rule such as BR-353 or --verify")
  console.log(arg, rule.note)
  for (const key of rule.keys) {
    const { file, name } = tests.get(key)
    console.log(key, file, name)
  }
  for (const file of rule.files) console.log(file)
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv[2])
