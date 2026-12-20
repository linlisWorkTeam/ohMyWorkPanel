import { existsSync, readFileSync, writeFileSync, mkdirSync, renameSync } from "node:fs";
import { join } from "node:path";
import { sha, contentHash, visualFrames } from "./visual.mjs";

export const root = join("output", "workbench-ux");
export const ruleVersion = "workbench-ux/1";
export const readJson = path => JSON.parse(readFileSync(path, "utf8"));
export const writeJson = (path, value) => {
  const tmp = path + "." + process.pid + ".tmp";
  writeFileSync(tmp, JSON.stringify(value, null, 2) + "\n");
  renameSync(tmp, path);
};
export function latest() {
  const { id, evidence } = readJson(join(root, "latest.json"));
  if (!/^[0-9TZ-]+$/.test(id)) throw new Error("Invalid UX run id");
  const directory = join(root, "runs", id);
  const report = readJson(join(directory, "report.json"));
  if (report.id !== id || report.evidence !== evidence) throw new Error("Latest receipt identity mismatch");
  return { directory, report };
}

const guidance = {
  contrast: "提高前景与背景的明度差，同时复核浅色和深色主题。",
  type: "检查字号令牌及继承，保留用户的阅读偏好。",
  touch: "扩大实际点击区域，检查相邻操作之间是否冲突。",
  overflow: "让容器收缩、长文本换行，表格或代码单独滚动。",
  name: "为按钮增加可见文字或可访问名称。",
  truth: "移除设计稿提示或缺少数据来源的成功结论。",
  obscured: "复核遮罩层级、焦点及视口边界。",
  "reading-area": "收紧固定区域，给正文留下阅读空间。",
  layout: "检查主题、字号、控件可见性和布局是否符合预期。",
  pixels: "对照基准、实图和差异图，确认变化的原因。",
  icon: "检查图标轮廓、颜色、遮挡和缺失的资源。",
  behavior: "按场景复现，核实状态来源及用户下一步操作。",
  fixture: "检查模拟回执或未声明的外部请求，禁止用空数据兜底。",
  evidence: "检查证据数量、摘要、场景和候选构建是否一致。",
  tools: "恢复构建或浏览器环境后重新执行。",
};

export function issue(task, frame, { rule, target, actual, expected, severity, next, source = "check" }) {
  const key = [ruleVersion, source, task, frame, rule, target];
  return { id: "UX-" + contentHash(key).slice(0,10), source, task, frame, rule, target, actual, expected,
    severity: severity ?? (["behavior","truth","obscured","overflow","evidence","tools","fixture"].includes(rule) ? "high" : "medium"),
    next: next ?? guidance[rule] };
}

// Evidence integrity and tool failures must never be counted as passing product tests.
export function stateOf(row) {
  if (row.issues.some(i => i.rule === "tools" || i.rule === "fixture")) return "tool_error";
  if (row.issues.some(i => i.rule === "evidence")) return "evidence_mismatch";
  if (!row.started) return "not_run";
  if (row.issues.some(i => i.source === "check")) return "failed";
  if (JSON.stringify(row.frames.map(frame => frame.step)) !== JSON.stringify(row.expected)) return "evidence_mismatch";
  return "passed";
}

export function verdict(report) {
  if (report.infrastructure) return "tool_error";
  const states = report.tasks.map(stateOf);
  if (!states.length) return "not_run";
  return ["tool_error","evidence_mismatch","failed","not_run"].find(state => states.includes(state)) ?? "passed";
}

export const framesOf = report => report.tasks.flatMap(t => t.frames);
export const issuesOf = report => [...new Map(report.tasks.flatMap(t => t.issues).map(i => [i.id,i])).values()];

export function evidenceId(report) {
  // Repeating the same build after baseline approval may change the comparison
  // verdict only. Keep all observed screens, metrics and behavioral results bound.
  return contentHash([report.schema, report.rules, report.candidate, report.renderer, report.infrastructure,
    report.tasks.map(row => [row.id, row.entry, row.viewport, row.expected, row.started,
      row.frames.map(f => [f.key, f.sha256, f.marks, f.metrics]),
      row.issues.filter(i => i.source === "check" &&
        !(i.target === "baseline" && i.rule === "evidence") && !["pixels","icon","layout"].includes(i.rule))])]);
}

export function verifyEvidence(report, directory, tasks) {
  if (report.schema !== 1 || report.rules !== ruleVersion || report.evidence !== evidenceId(report))
    throw new Error("Receipt identity mismatch");
  if (!report.candidate?.source || !report.renderer?.font) throw new Error("Missing build or environment evidence");
  if (JSON.stringify(report.tasks.map(t => [t.id,t.expected])) !== JSON.stringify(tasks.map(t => [t.id,t.keys])))
    throw new Error("Scenario manifest mismatch");
  for (const row of report.tasks) {
    if (!row.expected.length || new Set(row.expected).size !== row.expected.length) throw new Error("Invalid checkpoints");
    if (!row.started || JSON.stringify(row.expected) !== JSON.stringify(row.frames.map(f => f.step)))
      throw new Error("Incomplete journey: " + row.id);
    for (const frame of row.frames) {
      if (frame.key !== row.id + "-" + frame.step || frame.file !== "frames/" + frame.key + ".png")
        throw new Error("Unexpected evidence path");
      const bytes = readFileSync(join(directory,frame.file));
      if (bytes.length < 24 || bytes.toString("hex",0,8) !== "89504e470d0a1a0a" ||
          sha(bytes) !== frame.sha256 || bytes.readUInt32BE(16) !== row.viewport.width ||
          bytes.readUInt32BE(20) !== row.viewport.height) throw new Error("Bad screenshot: " + frame.key);
    }
  }
}

export function reconcile(previous, report) {
  const ledger = new Map(previous.map(item => [item.id, { ...item }]));
  const current = issuesOf(report);
  const seen = new Set(current.map(item => item.id));
  for (const found of current) {
    const prior = ledger.get(found.id);
    ledger.set(found.id, { ...found, firstSeen: prior?.firstSeen ?? report.id, lastSeen: report.id,
      occurrences: (prior?.occurrences ?? 0) + Number(prior?.lastSeen !== report.id),
      state: prior?.state === "resolved" ? "reopened" : prior?.state ?? "open",
      candidate: report.candidate?.source });
  }
  if (report.infrastructure) return [...ledger.values()];
  for (const item of ledger.values()) {
    if (seen.has(item.id) || item.state === "resolved") continue;
    const row = report.tasks.find(t => t.id === item.task);
    if (!row || stateOf(row) !== "passed") continue;
    if (item.rule !== "behavior" && !row.frames.some(f => f.key === item.frame)) continue;
    if (item.source === "review" && !report.review?.assessments?.some(a => a.frame === item.frame && a.verdict === "accepted")) continue;
    if (item.rule === "pixels" && !row.frames.some(f => f.key === item.frame && f.visual?.fullImage === "passed")) continue;
    item.state = "resolved";
    item.fixedIn = report.id;
  }
  return [...ledger.values()];
}

export function saveLedger(report, dir) {
  const path = join(root, "issues.json");
  const prior = existsSync(path) ? readJson(path) : [];
  const ledger = reconcile(prior, report);
  writeJson(join(dir, "issues.json"), ledger);
  writeJson(path, ledger);
  return ledger;
}

export function draftManifest(report) {
  const frames = Object.fromEntries(framesOf(report).filter(f => visualFrames.includes(f.key))
    .map(f => [f.key, { sha256: f.sha256, marks: f.marks }]));
  return { schema: 1, renderer: report.renderer, rules: report.rules, evidence: report.evidence,
    source: report.candidate.source, review: contentHash(report.review.assessments), frames };
}

export function initDirectory(id) {
  const dir = join(root, "runs", id);
  for (const name of ["frames","diff","reference"]) mkdirSync(join(dir, name), { recursive: true });
  return dir;
}
