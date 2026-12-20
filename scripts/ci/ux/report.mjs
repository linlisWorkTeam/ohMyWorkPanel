import { appendFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { framesOf, issuesOf, root, stateOf, verdict, writeJson, saveLedger } from "./evidence.mjs";
import { visualFrames } from "./visual.mjs";

const stateNames = {
  passed: "通过", failed: "未通过", tool_error: "工具异常", evidence_mismatch: "证据不匹配", not_run: "未执行",
  accepted: "评审通过", uncertain: "无法从画面判断", issue: "发现问题", incomplete: "仍需确认", findings: "有评审意见", review_required: "需人工看图",
};
const str = value => typeof value === "string" ? value : JSON.stringify(value);
const html = value => String(value ?? "").replace(/[&<>"']/g, s =>
  ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[s]);
const md = value => String(value ?? "").replace(/[<>|\n\r]/g, " ");
const link = frame => "[截图](" + frame.file + ")";
const badge = state => `<span class="badge ${html(state)}">${html(stateNames[state] ?? state)}</span>`;
const style = `
:root { color-scheme:light; font:15px/1.6 "Segoe UI","Microsoft YaHei",system-ui,sans-serif; color:#173137; background:#f3f7f7 }
*{box-sizing:border-box}body{margin:0 auto;padding:36px 5vw 80px;max-width:1480px}header,section,details{background:white;border:1px solid #d7e3e3;border-radius:14px;padding:20px;margin-bottom:16px}
h1,h2,h3,p{margin:0 0 .5em}h1{font-size:26px}h2{font-size:18px}a{color:#086352}b,summary{font-weight:600}summary{cursor:pointer}code{overflow-wrap:anywhere}small{font-size:13px}
small,p{color:#50666c}ul{padding-left:22px}.overall,.grid{display:grid;gap:14px;grid-template-columns:repeat(auto-fit,minmax(min(100%,260px),1fr))}
.overall>div{background:#eff6f4;padding:14px;border-radius:10px}.overall b{display:block;font-size:21px}.badge{display:inline-block;padding:3px 10px;background:#fff0dd;color:#884010;border-radius:7px;font-size:13px}
.passed,.accepted{background:#dbf2e9;color:#075844}.failed,.findings,.tool_error,.evidence_mismatch{background:#fee6e2;color:#9d2727}
figure{margin:8px 0 0;min-width:0}img{display:block;border-radius:8px;border:1px solid #c5d8d5;object-fit:contain;object-position:center;width:100%;height:220px;background:#e7efee}
figcaption{padding:6px 0;font-size:13px;overflow-wrap:anywhere}nav{display:flex;gap:14px;flex-wrap:wrap;margin:16px 0}details[open] summary{padding-bottom:14px}
article{border-top:1px solid #e0e8e8;padding:12px 0;overflow-wrap:anywhere}.meta{overflow-wrap:anywhere}a:focus-visible,summary:focus-visible{outline:3px solid #067561;outline-offset:3px}
@media(max-width:640px){body{padding:16px 10px}header,section,details{padding:14px}.overall{grid-template-columns:repeat(2,minmax(0,1fr))}summary,a{min-height:44px}}
`;

function frameCard(f) {
  const v = f.visual;
  const links = [f.reference && `<a href="${html(f.reference)}">基准图</a>`,
    f.diff && `<a href="${html(f.diff)}">差异图</a>`].filter(Boolean).join(" · ");
  return `<figure><a href="${html(f.file)}"><img loading="lazy" src="${html(f.file)}" alt="${html(f.key)}"></a>
    <figcaption><b>${html(f.key)}</b> ${links}
    ${v ? `<br>${badge(v.fullImage)} 全图差异 ${(v.ratio*100).toFixed(3)}% · ${v.icons.length} 个图标` : ""}
    <br><small>${f.metrics.contrast} 处对比度 · ${f.metrics.targets} 处触控</small></figcaption></figure>`;
}

export function publish(report, dir) {
  const frames = framesOf(report);
  const issues = issuesOf(report);
  const visual = frames.filter(f => f.visual);
  const exact = visual.filter(f => f.visual.fullImage === "passed").length;
  const portable = visual.filter(f => f.visual.mode === "portable").length;
  report.status = verdict(report);
  for (const row of report.tasks) row.status = stateOf(row);
  const passed = report.tasks.filter(row => row.status === "passed").length;
  const sum = key => frames.reduce((n,f) => n+f.metrics[key],0);
  const review = report.review?.status ?? "not_run";
  report.summary = { passed, planned: report.tasks.length, frames: frames.length, expectedFrames: report.tasks.reduce((n,r) => n+r.expected.length,0),
    exact, portable, plannedVisual: visualFrames.length, findings: issues.length, review };
  const ledger = saveLedger(report,dir);
  const unresolved = ledger.filter(i => i.state !== "resolved").length;
  const build = report.candidate?.source ?? "无候选摘要";
  const title = `工作台体验自动检查 · ${stateNames[report.status]}`;
  const summary = `业务链路 ${passed}/${report.tasks.length}，画面 ${frames.length}/${report.summary.expectedFrames}，同环境整图通过 ${exact}/${visualFrames.length}，跨环境比对 ${portable}，独立评审${stateNames[review]}。`;
  const find = id => frames.find(f => f.key === id);
  const screen = i => report.tasks.find(t => t.id === i.task)?.failure ?? find(i.frame);
  if (process.env.GITHUB_STEP_SUMMARY) {
    const failed = report.tasks.filter(row => row.status !== "passed");
    const md = ["## " + title, "", summary, "",
      "下载 workbench-ux 制品并解压，打开 runs 目录中的 index.html 查看截图、差异和复测建议。", "",
      ...(portable ? ["字体、平台或 Chromium 与基准不同。布局、颜色和图标参与检查，整图仍需人工核对。",""] : []),
      ...failed.map(t => "- `" + t.id + "` · " + stateNames[t.status]), ""];
    appendFileSync(process.env.GITHUB_STEP_SUMMARY,md.join("\n")+"\n");
  }
  const mdReport = [
    "# " + title, "", summary, "",
    "候选源码 SHA-256 `" + build + "`，规则 `" + report.rules + "`。", "",
    "合成数据，真实生产前端构建。桌面使用受控 IPC，网页使用受控 HTTP 和 WebSocket。未验证真实模型、操作系统原生窗口或数据库。", "",
    "[交互报告](index.html) · [结构化回执](report.json) · [问题历史](issues.json)", "",
    ...(report.infrastructure ? ["工具异常 " + md(report.infrastructure),""] : []),
    "## 业务链路", "", "| 编号 | 目标 | 验收 | 画面 |", "| --- | --- | --- | --- |",
    ...report.tasks.map(t => `| ${t.id} | ${t.title} | ${stateNames[t.status]} | ${t.frames.map(f=>link(f)).join(" ")} |`),
    "", "## 本次问题", "",
    ...(!issues.length ? ["没有记录到本次问题。请同时核对未执行的检查。"] : issues.map(i =>
      `- ${i.id} · ${i.severity} · ${i.frame} · ${md(i.target)} · 实际 ${md(str(i.actual))} · 期望 ${md(str(i.expected))}。${md(i.next)} ${screen(i) ? link(screen(i)) : ""}`)),
    "", "## 复现", "", "在仓库根目录运行 `pnpm run ux:check`。逐步操作见 `scripts/ci/ux/journeys.mjs` 对应编号。",
    "平台、字体或浏览器不同会转入布局、颜色和图标比对，整图仍需核查。未执行独立评审不能算作评审通过。", "",
  ].join("\n");
  const page = `<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src 'self' file:">
<title>${title}</title><style>${style}</style>
<body><header><small>ohMyWorkPanel · ${html(report.id)}</small><h1>工作台体验自动检查 ${badge(report.status)}</h1>
<p>真实构建与合成回执 · ${html(report.renderer?.platform)} · Chromium ${html(report.renderer?.chromium)}</p>
<div class="overall"><div>业务链路<b>${passed} / ${report.tasks.length}</b></div><div>画面证据<b>${frames.length} / ${report.summary.expectedFrames}</b></div>
<div>同环境整图通过<b>${exact} / ${visualFrames.length}</b></div><div>独立评审<b>${stateNames[review]}</b></div></div>
<nav><a href="#visual">截图对照</a><a href="#flows">业务链路</a><a href="#issues">问题记录</a><a href="#review">评审意见</a>
${report.candidate?.catalogue ? '<a href="design-system.html">交互组件目录</a>' : ""}<a href="report.json">原始回执</a></nav>
<p>对比度 ${sum("contrast")} 处，复杂背景未计算 ${sum("unknownBackground")} 处。触控尺寸 ${sum("targets")} 处，遮挡检测 ${sum("hitTests")} 处。重复画面分开统计。</p>
<p class="meta">候选源码 <code>${html(build)}</code></p>
${report.infrastructure ? "<p>" + html(report.infrastructure) + "</p>" : ""}</header>
<section id="issues"><h2>本次问题 · ${issues.length}</h2><p>本地历史尚未关闭 ${unresolved} 项。<a href="issues.json">查看跨次记录</a></p>
${issues.map(i => `<article><b>${html(i.id)} · ${html(i.severity)} · ${html(i.target)}</b><p>${html(i.frame)} · ${html(i.rule)} · 实际 ${html(str(i.actual))} · 期望 ${html(str(i.expected))}</p>${html(i.next)}
${screen(i) ? ` <a href="${html(screen(i).file)}">查看证据</a>` : ""}</article>`).join("")}</section>
<section id="visual"><h2>视觉回归</h2><p>每张图都能打开原尺寸。跨环境 ${portable} 张，只自动比对布局、颜色与图标，整图需人工确认。差异图用红色标出变化。</p>
<div class="grid">${frames.filter(f=>visualFrames.includes(f.key)).map(frameCard).join("")}</div></section>
<section id="review"><h2>独立评审 ${badge(review)}</h2><p>${html(report.review?.reviewer ?? "尚未收到与本次证据匹配的独立评审。")}</p>
${(report.review?.assessments ?? []).map(a=>`<article>${badge(a.verdict)} <b>${html(a.target)}</b> · <a href="${html(find(a.frame)?.file)}">${html(a.frame)}</a>
<p>${html(a.observation)}</p>${html(a.next)}</article>`).join("")}</section>
<h2 id="flows">业务链路</h2>${report.tasks.map(t=>`<details><summary>${badge(t.status)} ${html(t.title)} · ${t.viewport.width} × ${t.viewport.height}</summary>
<p>${html(t.id)} · ${html(t.entry)} · ${html(t.expected.join(" → "))}</p>
${t.failure ? `<a href="${html(t.failure.file)}">操作中断时的画面</a>` : ""}<div class="grid">${t.frames.map(frameCard).join("")}</div></details>`).join("")}
<p>运行 <code>pnpm run ux:check</code> 复现。桌面 IPC、网页 HTTP 和 WebSocket 均使用模拟回执。未连接真实模型、数据库或系统窗口。</p>
</body></html>`;
  writeFileSync(join(dir,"index.html"),page);
  writeFileSync(join(dir,"report.md"),mdReport);
  writeJson(join(dir,"report.json"),report);
  writeJson(join(root,"latest.json"),{ id: report.id, evidence: report.evidence, status: report.status });
  console.log(title, summary, "\n",join(dir,"index.html"));
}
