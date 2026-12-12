import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import assert from "node:assert/strict";

const run = (program, args) => execFileSync(program, args, { encoding: "utf8" }).trim();
const json = (path) => JSON.parse(readFileSync(path, "utf8"));
const out = "output/ci";
const vitest = json(out + "/vitest.json");
const rust = readFileSync(out + "/rust.log", "utf8");
const match = rust.match(/^test result: ok\. (\d+) passed; 0 failed; (\d+) ignored; 0 measured; 0 filtered out;/m);
assert.ok(match && Number(match[1]) > 0, "Rust suite is empty, filtered or failed");
assert.ok(vitest.success && vitest.numPassedTests > 0, "Vitest suite is empty or failed");
const versions = {
  node: process.versions.node,
  pnpm: process.env.npm_config_user_agent?.split(" ")[0].split("/")[1],
  rustc: run("rustc", ["--version"]).split(" ")[1],
  cargo: run("cargo", ["--version"]),
};
const report = {
  commit: run("git", ["rev-parse", "HEAD"]),
  dirty: Boolean(run("git", ["status", "--porcelain"])),
  base: process.env.AI_HARNESS_BASE_REF,
  versions,
  platform: process.platform,
  image: process.env.ImageVersion,
  vitest: { passed: vitest.numPassedTests, files: vitest.testResults.length },
  rust: { passed: Number(match[1]), ignored: Number(match[2]) },
};
writeFileSync(out + "/suite.json", JSON.stringify(report, null, 2) + "\n");
if (process.env.GITHUB_ACTIONS === "true") {
  assert.equal(versions.node, readFileSync(".node-version", "utf8").trim());
  assert.equal("pnpm@" + versions.pnpm, json("package.json").packageManager);
  assert.equal(versions.rustc, readFileSync("rust-toolchain.toml", "utf8").match(/channel = "([^"]+)"/)[1]);
}
