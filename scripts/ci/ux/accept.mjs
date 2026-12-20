import { copyFileSync, mkdirSync } from "node:fs";
import { join } from "node:path";
import { requireCurrentBuild } from "./candidate.mjs";
import { journeys } from "./journeys.mjs";
import { applyReview } from "./review.mjs";
import { publish } from "./report.mjs";
import { latest, draftManifest, verifyEvidence, readJson, writeJson, issuesOf } from "./evidence.mjs";
import { baselines, needsFirstReview, visualFrames } from "./visual.mjs";

const [action, argument] = process.argv.slice(2).filter(a => a !== "--");
const { directory, report } = latest();
if (action === "review" && argument) {
  applyReview(report, directory, journeys, readJson(argument));
  publish(report, directory);
  console.log("Review:", report.review.status);
} else if (action === "baseline") {
  if (process.env.CI) throw new Error("CI cannot approve new baselines");
  requireCurrentBuild(report);
  verifyEvidence(report, directory, journeys);
  if (!report.review) throw new Error("An independent review of this exact candidate is required");
  applyReview(report, directory, journeys, report.review);
  if (report.infrastructure || !argument || argument !== report.evidence)
    throw new Error("Inspect the screenshots first. Supply the complete evidence id: " + report.evidence);
  const unexpected = issuesOf(report).filter(i => {
    if (i.source === "review") return true;
    if (i.rule === "evidence" && i.target === "baseline" && i.actual === "missing" &&
        needsFirstReview(i.frame)) return false;
    return !["layout","pixels","icon"].includes(i.rule);
  });
  if (unexpected.length) throw new Error("Resolve product, tool or evidence issues before approval");
  for (const key of visualFrames) {
    if (!report.review.assessments.some(a => a.frame === key && a.verdict === "accepted"))
      throw new Error("Independent visual assessment required: " + key);
  }
  const manifest = draftManifest(report);
  for (const name of visualFrames) {
    if (!Object.keys(manifest.frames[name]?.marks ?? {}).some(key => key.endsWith(" svg")))
      throw new Error("Missing icon anchors for " + name);
  }
  mkdirSync(baselines, { recursive: true });
  for (const name of visualFrames)
    copyFileSync(join(directory,"frames",name+".png"), join(baselines,name+".png"));
  writeJson(join(baselines,"manifest.json"),manifest);
  console.log("Approved",visualFrames.length,"reference images. Rerun pnpm run ux:check to verify.");
} else {
  throw new Error("Use review <submission.json> or baseline <evidence id>");
}
