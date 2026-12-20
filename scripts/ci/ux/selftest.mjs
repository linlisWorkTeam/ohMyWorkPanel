import { before, after, test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, writeFileSync, unlinkSync, rmdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { chromiumOptions } from "./browser.mjs";
import { audit } from "./audit.mjs";
import { compareFrame, needsFirstReview, contentHash, checkLandmarks, sha, visualFrames } from "./visual.mjs";
import { issue, stateOf, verdict, evidenceId, verifyEvidence, reconcile, ruleVersion, readJson } from "./evidence.mjs";
import { applyReview, reviewAreas, requestReview } from "./review.mjs";
import { journeys } from "./journeys.mjs";

let browser;
before(async () => { browser = await chromium.launch(chromiumOptions); });
after(async () => { await browser?.close(); });

const task = () => ({ id: "story", started: true, frames: [{ step:"one",key:"story-one" }], expected:["one"], issues:[] });
const finding = (rule, target = "button") => issue("story","story-one",{ rule,target,actual:9,expected:12 });

test("the visual inventory is unique and backed by declared journey checkpoints", () => {
  const inventory = journeys.flatMap(j => j.keys.map(k=>j.id+"-"+k));
  assert.equal(inventory.length,new Set(inventory).size);
  assert.equal(new Set(visualFrames).size,visualFrames.length);
  const reviewed = Object.values(reviewAreas).flat();
  assert.equal(reviewed.length,new Set(reviewed).size);
  for (const key of reviewed) assert.ok(inventory.includes(key),key);
  for (const key of visualFrames) assert.ok(reviewed.includes(key),"Unreviewed baseline " + key);
});

test("omissions, fixture errors, mismatched evidence and product failures never pass", () => {
  const valid = task();
  assert.equal(stateOf(valid),"passed");
  for (const [change,want] of [
    [{ started:false },"not_run"],
    [{ frames:[] },"evidence_mismatch"],
    [{ frames:[...valid.frames,...valid.frames] },"evidence_mismatch"],
    [{ issues:[finding("contrast")] },"failed"],
    [{ issues:[finding("fixture"),finding("behavior")] },"tool_error"],
    [{ issues:[finding("evidence")] },"evidence_mismatch"],
  ]) {
    const bad = { ...valid, ...change };
    assert.equal(stateOf(bad),want);
    assert.notEqual(verdict({ tasks:[valid,bad] }),"passed");
  }
  assert.equal(verdict({ tasks:[] }),"not_run");
  assert.equal(verdict({ tasks:[valid], infrastructure:"build failed" }),"tool_error");
});

test("deduplication, incomplete retry, real recovery and recurrence keep the issue history", () => {
  const failed = { ...task(), issues:[finding("contrast"),finding("contrast")] };
  const run = (id,row) => ({ id,tasks:[row] });
  const one = reconcile([],run("one",failed));
  assert.equal(one.length,1);
  assert.equal(reconcile(one,run("one",failed))[0].occurrences,1);
  const two = reconcile(one,run("two",{ ...task(),frames:[] }));
  assert.equal(two[0].state,"open");
  assert.equal(reconcile(two,{ ...run("bad",task()), infrastructure:"changed" })[0].state,"open");
  const three = reconcile(two,run("three",task()));
  assert.equal(three[0].state,"resolved");
  const four = reconcile(three,run("four",failed));
  assert.equal(four[0].state,"reopened");
  assert.equal(four[0].occurrences,2);
  assert.equal(four[0].id,one[0].id);
});

test("the browser catches seeded defects and ignores controls behind a modal", async () => {
  const page = await browser.newPage({ viewport:{ width:390,height:740 },hasTouch:true });
  try {
    await page.setContent('<main class="pv-root" style="background:white;color:black">DESIGN PREVIEW' +
      '<article class="bubble" style="width:300px"><p style="font-size:9px;color:#aaa">Low contrast</p></article>' +
      '<button class="send" style="width:20px;height:20px"></button>' +
      '<div style="position:absolute;inset:0;width:500px"></div><dialog aria-label="demo">' +
      '<button style="width:54px;height:48px">Done</button></dialog></main>');
    const found = await page.evaluate(audit);
    for (const rule of ["overflow","truth","touch","type","contrast","obscured","name"])
      assert.ok(found.some(i => i.rule === rule),rule);
    await page.evaluate(() => {
      document.querySelector("main").firstChild.remove();
      document.querySelector("main > div").remove();
      document.querySelector("dialog").showModal();
    });
    assert.deepEqual(await page.evaluate(audit),[]);
    await page.evaluate(() => {
      document.querySelector("dialog").close();
      document.querySelector("p").style.cssText="font-size:15px;color:color-mix(in srgb,black 95%,white)";
      document.querySelector(".send").style.cssText="width:44px;height:44px";
      document.querySelector(".send").textContent="Send";
    });
    const clean=await page.evaluate(audit,true);
    assert.deepEqual(clean.issues,[]);
    assert.ok(clean.metrics.contrast > 0 && clean.metrics.targets > 0);
  } finally { await page.close(); }
});

test("a new checkpoint can be reviewed without replacing a damaged reference", () => {
  const directory = mkdtempSync(join(tmpdir(), "workpanel-first-"));
  const [known, added] = visualFrames;
  const file = join(directory, added + ".png"), manifest = join(directory, "manifest.json");
  try {
    assert.equal(needsFirstReview(added, directory), true);
    writeFileSync(manifest, JSON.stringify({ schema:1, frames:{ [known]:{} } }));
    assert.equal(needsFirstReview(added, directory), true);
    assert.equal(needsFirstReview(known, directory), false);
    writeFileSync(file, "orphaned");
    assert.equal(needsFirstReview(added, directory), false);
    assert.equal(needsFirstReview("unknown", directory), false);
  } finally {
    unlinkSync(file);
    unlinkSync(manifest);
    rmdirSync(directory);
  }
});

test("same image passes, local visual drift is detected and corrupted reference is not a comparison", async () => {
  const directory = mkdtempSync(join(tmpdir(),"workpanel-ux-"));
  const page = await browser.newPage({ viewport: { width: 1000, height: 720 } });
  const name = visualFrames[0];
  const file = join(directory,name+".png"), contract = join(directory,"manifest.json");
  try {
    await page.setContent('<svg width="30" height="30" style="position:fixed;top:0;left:0"><rect width="30" height="30"/></svg>');
    const original = await page.screenshot();
    const marks = { ".logo svg":{ box:[0,0,30,30] } };
    const env = { platform:"test",chromium:"test",font:"fixed",scale:1 };
    writeFileSync(file,original);
    writeFileSync(contract,JSON.stringify({ schema:1,renderer:env,frames:{ [name]:{ sha256:sha(original),marks } } }));
    const same = await compareFrame(page,name,original,marks,env,directory);
    assert.equal(same.summary.changed,0);
    assert.deepEqual(same.issues,[]);
    await page.locator("rect").evaluate(el=>el.setAttribute("fill","white"));
    const regression = await page.screenshot();
    const bad = await compareFrame(page,name,regression,marks,env,directory);
    assert.equal(bad.summary.changed,900);
    assert.ok(bad.diff?.length && bad.issues.some(i=>i.rule==="pixels"));
    const other = await compareFrame(page,name,regression,marks,{...env,font:"other"},directory);
    assert.equal(other.summary.fullImage,"review_required");
    assert.ok(other.issues.some(i=>i.rule==="icon"));
    assert.equal(checkLandmarks({ ".header":{ box:[0,0,100,50] } },{ ".header":{ box:[0,0,150,50] } }).length,1);
    writeFileSync(file,"corrupt");
    await assert.rejects(compareFrame(page,name,original,marks,env,directory),/checksum/);
  } finally {
    await page.close();
    for (const path of [file,contract]) { try { unlinkSync(path); } catch {} }
    rmdirSync(directory);
  }
});

test("candidate and screenshot digests bind reviews, duplicate evidence never counts twice", async () => {
  const directory = mkdtempSync(join(tmpdir(),"workpanel-review-"));
  mkdirSync(join(directory,"frames"));
  const page = await browser.newPage({ viewport:{width:100,height:100} });
  const file = join(directory,"frames","story-one.png");
  try {
    const image = await page.screenshot();
    writeFileSync(file,image);
    const row = { ...task(), viewport:{width:100,height:100} };
    const frame = row.frames[0];
    Object.assign(frame,{ file:"frames/story-one.png",sha256:sha(image) });
    const plans = [{id:"story",keys:["one"]}];
    const report = { schema:1, rules:ruleVersion, tasks:[row], candidate:{source:contentHash("build")},renderer:{font:"test"} };
    report.evidence=evidenceId(report);
    verifyEvidence(report,directory,plans);
    const empty = {schema:1, reviewer:"test",evidence:report.evidence,assessments:[]};
    assert.throws(()=>applyReview(report,directory,plans,empty),/Outstanding/);
    assert.throws(()=>applyReview(report,directory,plans,{...empty,evidence:"other"}),/identity/);
    assert.throws(()=>verifyEvidence({...report,candidate:{source:"other"}},directory,plans),/identity/);
    frame.metrics={contrast:12};
    assert.throws(()=>verifyEvidence(report,directory,plans),/identity/);
    delete frame.metrics;
    row.issues.push(finding("behavior"));
    assert.throws(()=>verifyEvidence(report,directory,plans),/identity/);
    row.issues=[];
    const twice={...report, tasks:[{...row,frames:[frame,frame]}]};
    twice.evidence=evidenceId(twice);
    assert.throws(()=>verifyEvidence(twice,directory,plans),/Incomplete/);
    writeFileSync(file,"wrong");
    assert.throws(()=>verifyEvidence(report,directory,plans),/Bad screenshot/);
  } finally {
    await page.close();
    try { unlinkSync(file); } catch {}
    rmdirSync(join(directory,"frames"));
    rmdirSync(directory);
  }
});

test("review needs all cited frames and keeps findings open until the same frame passes", async () => {
  const directory = mkdtempSync(join(tmpdir(),"workpanel-rubric-"));
  const files = [];
  const page = await browser.newPage({ viewport:{width:100,height:100} });
  const packet = join(directory,"review-request.json");
  mkdirSync(join(directory,"frames"));
  try {
    const image = await page.screenshot();
    const tasks = [];
    for (const key of Object.values(reviewAreas).flat()) {
      const i = key.lastIndexOf("-");
      const id = key.slice(0,i), step = key.slice(i+1);
      const row = tasks.find(t => t.id === id) ??
        { id, expected:[], frames:[], issues:[], started:true, viewport:{width:100,height:100} };
      if (!tasks.includes(row)) tasks.push(row);
      const file = "frames/" + key + ".png";
      files.push(join(directory,file));
      writeFileSync(files.at(-1),image);
      row.expected.push(step);
      row.frames.push({ key, step, file, sha256:sha(image) });
    }
    const plans = tasks.map(({id,expected}) => ({ id,keys:expected }));
    const r = { schema:1, id:"original", tasks, rules:ruleVersion, candidate:{ source:sha("fixture") },renderer:{font:"test"} };
    r.evidence=evidenceId(r);
    requestReview(r,directory);
    const { frames } = readJson(packet);
    const assessments = frames.map(({area,frame,sha256}) =>
      ({ area, frame, sha256, verdict:"accepted", target:"fixture", observation:"isolated test image" }));
    const evaluate = items => applyReview(r,directory,plans,{schema:1,reviewer:"selftest",evidence:r.evidence,assessments:items});
    assert.throws(()=>evaluate([assessments[0],...assessments]),/duplicate/);
    assert.throws(()=>evaluate([{...assessments[0],sha256:"wrong"},...assessments.slice(1)]),/screenshot mismatch/);
    const failing = { ...assessments[0],verdict:"issue" };
    assert.throws(()=>evaluate([failing,...assessments.slice(1)]),/Incomplete/);
    evaluate([{ ...failing,severity:"medium",next:"inspect" },...assessments.slice(1)]);
    assert.equal(r.review.status,"findings");
    const first = reconcile([],r);
    assert.equal(first.length,1);
    r.id="unknown";
    evaluate([{ ...assessments[0],verdict:"uncertain" },...assessments.slice(1)]);
    assert.equal(r.review.status,"incomplete");
    assert.equal(reconcile(first,r)[0].state,"open");
    r.id="fixed";
    evaluate(assessments);
    assert.equal(r.review.status,"accepted");
    assert.equal(reconcile(first,r)[0].state,"resolved");
  } finally {
    await page.close();
    for (const file of [...files,packet]) { try { unlinkSync(file); } catch {} }
    rmdirSync(join(directory,"frames"));
    rmdirSync(directory);
  }
});

test("portable comparisons cannot resolve an open whole-screen regression", () => {
  const failed = { ...task(), issues:[finding("pixels")] };
  const first = reconcile([],{ id:"one",tasks:[failed] });
  const run = (id, fullImage) => ({ id,tasks:[{ ...task(),frames:[{...task().frames[0],visual:{fullImage}}] }] });
  assert.equal(reconcile(first,run("two","review_required"))[0].state,"open");
  assert.equal(reconcile(first,run("three","passed"))[0].state,"resolved");
});
