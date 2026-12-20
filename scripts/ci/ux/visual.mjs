import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

export const baselines = join(import.meta.dirname, "baselines");
export const visualFrames = [
  "components-light", "components-dark", "bootstrap-admin", "web-login",
  "new-phone-guide", "new-phone-confirm", "cloud-claim", "paused-reason",
  "layout-1440-chat", "layout-1024-chat", "mobile-chat", "mobile-members",
  "error-failure", "history-phone-bottom", "preferences-phone-large", "platform-monitor", "platform-phone-monitor",
];
export const sha = value => createHash("sha256").update(value).digest("hex");
export const contentHash = value => sha(JSON.stringify(value));
export function bundleHash(bundle) {
  return contentHash([...bundle.keys()].sort().map(name => [name, sha(bundle.get(name).body)]));
}

// A real raster probe, not just navigator.platform. Missing CJK fonts and different
// antialiasing on hosted runners must not silently bless new full-screen baselines.
export async function renderer(page, version) {
  const probe = await page.evaluate(() => {
    const sample = document.createElement("canvas");
    sample.width = 650;
    sample.height = 80;
    const ctx = sample.getContext("2d");
    for (const [i, size] of ["14px", "600 18px"].entries()) {
      ctx.font = size + ' "Segoe UI Variable Text","Segoe UI","PingFang SC","Microsoft YaHei UI","Microsoft YaHei",system-ui,sans-serif';
      ctx.fillText("ohMyWorkPanel · 工作台与交付 0123456789", 8, 24+i*36);
    }
    return sample.toDataURL();
  });
  return { chromium: version, platform: process.platform, font: sha(probe), scale: 1, raster: "software-srgb-v1" };
}

export function landmarks() {
  const selectors = [
    ".rail", ".sidebar", ".header", "#tabs", ".transcript", ".composer", ".inspector",
    ".rightTabs", ".membersBtn", ".message .bubble", ".message .messageMeta time", ".tabs button",
    ".pageHeading", ".monitor-alerts", ".usage-summary [data-high=true] dd",
    ".ui-product-name", ".ui-page-header h1", ".ui-badge", ".ui-button.is-primary",
    ".ui-page-section", ".auth-card", ".auth-card h1", ".desktop-setup-brand", ".ui-form-control input",
    ".goal-pause strong", ".goal-detail h2", ".goal-library", ".group-create .group-create-role", ".ui-modal",
    ".ui-modal-close svg", ".group-title .currentGroupName", ".header .headRight", ".trigger-values",
    ".failureNotice strong", ".memberInfo small", ".runLine",
    ".logo svg", ".ui-product-name svg", ".header .mobileOnly svg", ".header .projectIcon svg",
    ".backToGroup svg", ".rightTabs .ui-icon-button svg",
  ];
  const result = {};
  const drawer = document.querySelector(".ui-modal,dialog[open]") ?? document.querySelector("aside.open");
  for (const selector of selectors) {
    const el = document.querySelector(selector);
    if (!el?.checkVisibility() || (drawer && !drawer.contains(el))) continue;
    const b = el.getBoundingClientRect();
    const css = getComputedStyle(el);
    result[selector] = {
      box: [b.x,b.y,b.width,b.height].map(Math.round),
      color: css.color, fill: css.backgroundColor, font: css.fontSize, radius: css.borderTopLeftRadius,
    };
  }
  return result;
}

// Geometry and palette must agree on every OS. Text can wrap on a different OS,
// so only fixed layout anchors get a pixel position budget.
export function checkLandmarks(expected, actual) {
  const failures = [];
  for (const key of new Set([...Object.keys(expected), ...Object.keys(actual)])) {
    const a = expected[key], b = actual[key];
    const note = (prop, old, value) => failures.push({
      rule: "layout", target: key + " " + prop, expected: old, actual: value,
    });
    if (!a || !b) { note("visible", !!a, !!b); continue; }
    for (const prop of ["color","fill","font","radius"]) {
      if (a[prop] !== b[prop]) note(prop, a[prop], b[prop]);
    }
    if ([".rail",".sidebar",".inspector",".header","#tabs",".transcript",".composer",".auth-card"].includes(key)) {
      for (const [i, prop] of [[0,"left"],[2,"width"]]) {
        if (Math.abs(a.box[i] - b.box[i]) > 3) note(prop, a.box[i], b.box[i]);
      }
    }
    if ([".header","#tabs",".composer",".rightTabs"].includes(key) && Math.abs(a.box[3] - b.box[3]) > 12)
      note("height", a.box[3], b.box[3]);
    if (key.endsWith(" svg") && (a.box[2] !== b.box[2] || a.box[3] !== b.box[3]))
      note("size", a.box.slice(2), b.box.slice(2));
  }
  return failures;
}

// Decode with Chromium itself. Pixel coordinates are CSS pixels (device scale 1).
// A local tile catches small, high-impact changes hidden by a large canvas.
export async function pixelDiff({ before, after, beforeMarks = {}, afterMarks = {} }) {
  async function pixels(data) {
    const img = new Image();
    img.src = "data:image/png;base64," + data;
    await img.decode();
    const canvas = document.createElement("canvas");
    canvas.width = img.width;
    canvas.height = img.height;
    const ctx = canvas.getContext("2d");
    ctx.drawImage(img,0,0);
    return ctx.getImageData(0,0,img.width,img.height);
  }
  const [a,b] = await Promise.all([pixels(before),pixels(after)]);
  if (a.width !== b.width || a.height !== b.height) throw new Error("Screenshot dimension mismatch");
  const { width, height } = a;
  const canvas = document.createElement("canvas");
  canvas.width = width; canvas.height = height;
  const ctx = canvas.getContext("2d");
  const diff = ctx.createImageData(width,height);
  const tile = 48;
  const cols = Math.ceil(width/tile);
  const local = new Uint16Array(cols * Math.ceil(height/tile));
  const distance = (i,j) => Math.max(...[0,1,2].map(k => Math.abs(a.data[i+k]-b.data[j+k])));
  let changed = 0;
  for (let y=0; y<height; y++) for (let x=0; x<width; x++) {
    const i = (x+y*width)*4;
    const delta = Math.max(Math.abs(a.data[i]-b.data[i]), Math.abs(a.data[i+1]-b.data[i+1]), Math.abs(a.data[i+2]-b.data[i+2]));
    if (delta > 28) {
      changed++;
      local[Math.floor(x/tile)+Math.floor(y/tile)*cols]++;
      diff.data[i] = 224; diff.data[i+1] = 22; diff.data[i+2] = 95;
    } else {
      const shade = 178 + Math.round(b.data[i+1] * .26);
      diff.data[i] = diff.data[i+1] = diff.data[i+2] = shade;
    }
    diff.data[i+3] = 255;
  }
  // Compare the actual painted icon crops even when font rasterization differs.
  // A one pixel registration tolerance covers fractional centres.
  const icons = [];
  for (const [key, mark] of Object.entries(beforeMarks)) {
    if (!key.endsWith(" svg") || !afterMarks[key]) continue;
    const [x0,y0,w,h] = mark.box, [x1,y1] = afterMarks[key].box;
    if (x0<0 || y0<0 || x0+w>width || y0+h>height) continue;
    let best = 1;
    for (let dx=-1; dx<=1; dx++) for (let dy=-1; dy<=1; dy++) {
      if (x1+dx<0 || y1+dy<0 || x1+dx+w>width || y1+dy+h>height) continue;
      let sum=0;
      for (let y=0; y<h; y++) for (let x=0; x<w; x++)
        sum += distance(4*((y0+y)*width+x0+x),4*((y1+y+dy)*width+x1+x+dx));
      best = Math.min(sum/(255*w*h),best);
    }
    icons.push({ key, delta: +best.toFixed(5) });
  }
  if (changed) ctx.putImageData(diff,0,0);
  return { width, height, changed, ratio: changed/(width*height), peak: Math.max(...local)/(tile*tile), icons,
    diff: changed ? canvas.toDataURL().split(",")[1] : null };
}

// A newly added checkpoint needs its first review. A missing file for a
// previously recorded checkpoint is damaged evidence and must not be blessed.
export function needsFirstReview(name, directory = baselines) {
  if (!visualFrames.includes(name) || existsSync(join(directory, name + ".png"))) return false;
  const file = join(directory, "manifest.json");
  if (!existsSync(file)) return true;
  const manifest = JSON.parse(readFileSync(file, "utf8"));
  return manifest.schema === 1 && !Object.hasOwn(manifest.frames, name);
}

export const limits = { ratio: .0015, peak: .1, icon: .13 };
export async function compareFrame(page, name, actual, marks, environment, directory = baselines) {
  const manifest = JSON.parse(readFileSync(join(directory, "manifest.json"), "utf8"));
  const ref = manifest.frames[name];
  if (!ref || manifest.schema !== 1 || !visualFrames.includes(name)) throw new Error("Missing visual contract: " + name);
  const approved = readFileSync(join(directory, name + ".png"));
  if (sha(approved) !== ref.sha256) throw new Error("Baseline checksum mismatch: " + name);
  const identicalRenderer = ["platform","chromium","font","scale","raster"].every(k => manifest.renderer[k] === environment[k]);
  const { diff, ...stats } = await page.evaluate(pixelDiff, {
    before: approved.toString("base64"), after: actual.toString("base64"), beforeMarks: ref.marks, afterMarks: marks,
  });
  const issues = checkLandmarks(ref.marks, marks);
  for (const { key, delta } of stats.icons) if (delta > limits.icon)
    issues.push({ rule: "icon", target: key, actual: delta, expected: limits.icon });
  if (!stats.icons.length) issues.push({ rule: "icon", target: name, actual: 0, expected: "至少 1 个可比图标" });
  const changed = stats.ratio > limits.ratio || stats.peak > limits.peak;
  if (identicalRenderer && changed) issues.push({ rule: "pixels", target: name,
    actual: [stats.ratio,stats.peak], expected: [limits.ratio,limits.peak] });
  return {
    summary: { ...stats, reference: ref.sha256, mode: identicalRenderer ? "exact" : "portable",
      fullImage: identicalRenderer ? (changed ? "failed" : "passed") : "review_required" },
    diff: diff && Buffer.from(diff, "base64"), approved, issues,
  };
}
