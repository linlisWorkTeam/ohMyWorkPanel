import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { contentHash, sha } from "./visual.mjs";

const git = args => execFileSync("git", args, { encoding: "utf8", maxBuffer: 16*1024*1024 }).trim();
export const revision = () => git(["rev-parse","HEAD"]);

export function sourceHash() {
  const files = git(["ls-files","-z","--cached","--others","--exclude-standard","--",
    "src","public","index.html","package.json","pnpm-lock.yaml","vite.config.ts","vite.config.web.ts",
    "scripts/ci/ux","scripts/ci/desktop-bundle.mjs"]).split("\0").filter(name =>
      name && !name.includes("/baselines/") && existsSync(name)).sort();
  if (!files.includes("src/App.tsx") || !files.includes("scripts/ci/ux/run.mjs")) throw new Error("Incomplete source inventory");
  return contentHash(files.map(file => [file,sha(readFileSync(file))]));
}

export function requireCurrentBuild(report) {
  if (report.candidate?.revision !== revision() || report.candidate?.source !== sourceHash())
    throw new Error("Candidate changed. Run pnpm run ux:check again before updating the baseline.");
}
