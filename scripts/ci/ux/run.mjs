import { revision, sourceHash, requireCurrentBuild } from "./candidate.mjs";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { build } from "vite";
import { chromium } from "playwright-core";
import { captureDesktop, captureWeb } from "../desktop-bundle.mjs";
import { chromiumOptions, openWorkbench, settle } from "./browser.mjs";
import { buildCatalogue } from "./catalogue.mjs";
import { audit } from "./audit.mjs";
import { journeys } from "./journeys.mjs";
import { evidenceId, initDirectory, issue, ruleVersion, stateOf } from "./evidence.mjs";
import { bundleHash, compareFrame, landmarks, renderer, sha, visualFrames, needsFirstReview } from "./visual.mjs";
import { requestReview } from "./review.mjs";
import { publish } from "./report.mjs";

const id = new Date().toISOString().replace(/[:.]/g,"-");
const directory = initDirectory(id);
const rowFor = ({ id, title, keys, options }) => ({
  id, title, expected: keys, started: false, frames: [], issues: [],
  entry: options.web ? "Web" : options.kind === "catalogue" ? "UI" : "Desktop",
  viewport: { width: options.width, height: options.height },
  theme: options.dark ? "dark" : "light", touch: options.touch ?? options.width <= 720,
});
const report = { schema: 1, id, rules: ruleVersion, node: process.version, tasks: journeys.map(rowFor) };

async function bundles() {
  const desktop = "output/ux-build/desktop", web = "output/ux-build/web";
  for (const [outDir, configFile] of [[desktop,"vite.config.ts"],[web,"vite.config.web.ts"]]) {
    await build({ configFile, logLevel: "error", build: { outDir } });
  }
  const result = { Desktop: captureDesktop(desktop), Web: captureWeb(web), UI: await buildCatalogue() };
  writeFileSync(join(directory,"design-system.html"),result.UI.get("index.html").body);
  return result;
}

async function execute(browser, decoder, bundle, row, plan) {
  row.started = true;
  let env;
  const save = async step => {
    const key = row.id + "-" + step;
    const { page } = env;
    await page.mouse.move(0,0);
    await settle(page);
    const { metrics, issues } = await page.evaluate(audit, true);
    const marks = visualFrames.includes(key) ? await page.evaluate(landmarks) : undefined;
    const image = await page.screenshot({ animations: "disabled", caret: "hide", scale: "css" });
    const frame = { step, key, metrics, marks, file: "frames/" + key + ".png", sha256: sha(image) };
    writeFileSync(join(directory,frame.file), image);
    row.frames.push(frame);
    for (const item of issues) row.issues.push(issue(row.id,key,item));
    if (!marks) return;
    try {
      if (needsFirstReview(key)) {
        row.issues.push(issue(row.id,key, { rule: "evidence", target: "baseline", actual: "missing", expected: key }));
        return;
      }
      const result = await compareFrame(decoder,key,image,marks,report.renderer);
      frame.visual = result.summary;
      frame.reference = "reference/" + key + ".png";
      writeFileSync(join(directory,frame.reference), result.approved);
      if (result.diff) {
        frame.diff = "diff/" + key + ".png";
        writeFileSync(join(directory,frame.diff),result.diff);
      }
      for (const item of result.issues) row.issues.push(issue(row.id,key,item));
    } catch (error) {
      row.issues.push(issue(row.id,key, { rule: "evidence", target: "baseline", actual: error.message, expected: key }));
    }
  };
  const capture = async step => {
    if (step !== row.expected[row.frames.length]) throw new Error("Unexpected checkpoint: " + step);
    await save(step);
  };
  let failure;
  try {
    env = await openWorkbench(browser,bundle,plan.options);
    await plan.run({ ...env, capture });
    await settle(env.page);
  } catch (error) {
    failure = error;
    if (env && !env.page.isClosed()) {
      const file = "frames/" + row.id + "-exception.png";
      try {
        const png = await env.page.screenshot({ path: join(directory,file), timeout: 2000 });
        row.failure = { file, sha256: sha(png) };
      } catch { /* The original error is the useful diagnostic. */ }
    }
  } finally {
    await env?.context.close();
  }
  const step = row.expected[row.frames.length] ?? "end";
  const errors = [...new Set(env?.errors ?? [])];
  for (const error of errors) row.issues.push(issue(row.id,row.id + "-" + step, {
    rule: error.startsWith("Unexpected") ? "fixture" : "behavior", target: "browser", actual: error, expected: "无异常",
  }));
  if (failure) {
    const message = failure.message.slice(0,600);
    const rule = /Unexpected (fixture|Web)|browser.*closed|Target.*closed|^ENOENT|^EACCES|^ENOSPC/i.test(message) ? "tools" : "behavior";
    row.issues.push(issue(row.id,row.id+"-"+step, { rule, target: step, actual: message, expected: row.title }));
  } else if (row.frames.length !== plan.keys.length) {
    row.issues.push(issue(row.id,row.id+"-"+step,{ rule:"evidence", target:"steps",
      actual:row.frames.map(f=>f.step), expected:row.expected }));
  }
  console.log(row.id, stateOf(row), row.frames.length + "/" + row.expected.length, row.issues.map(i=>i.rule).join(","));
}

let browser;
try {
  const source = sourceHash();
  const builds = await bundles();
  report.candidate = { source, revision: revision(), desktop: bundleHash(builds.Desktop),
    web: bundleHash(builds.Web), catalogue: bundleHash(builds.UI) };
  browser = await chromium.launch(chromiumOptions);
  const decoder = await browser.newPage({ deviceScaleFactor: 1 });
  report.renderer = await renderer(decoder,browser.version());
  for (const [i, row] of report.tasks.entries()) await execute(browser,decoder,builds[row.entry],row,journeys[i]);
  requireCurrentBuild(report);
} catch (error) {
  report.infrastructure = error.message.slice(0,1000);
  console.error(report.infrastructure);
} finally {
  await browser?.close();
  report.evidence = evidenceId(report);
  requestReview(report,directory);
  publish(report,directory);
  if (report.status !== "passed") process.exitCode = 1;
}
