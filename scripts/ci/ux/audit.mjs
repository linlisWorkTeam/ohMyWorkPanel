// Evaluated inside Chromium against rendered controls. Never include chat text,
// form values, paths or clipboard contents in an issue key.
export function audit(includeMetrics = false) {
  const findings = [];
  const metrics = { contrast: 0, unknownBackground: 0, targets: 0, typography: 0, containers: 0, hitTests: 0 };
  const root = document.querySelector(".pv-root");
  // A native dialog sits ABOVE the drawer it came from, irrespective of DOM order.
  const current = document.querySelector("dialog[open]") ?? document.querySelector(".ui-modal, .modal-backdrop")
    ?? document.querySelector("[aria-modal=true], .inspector.open, .sidebar.open") ?? document;
  const note = (rule, target, actual, expected) => findings.push({ rule, target, actual, expected });
  const visible = el => el.checkVisibility({ visibilityProperty: true, opacityProperty: true }) && !el.closest("[inert]");
  const select = selector => [...current.querySelectorAll(selector)].filter(visible);
  const label = el => {
    const tag = el.tagName.toLowerCase();
    const parent = el.parentElement?.closest("[class]");
    const prefix = parent?.classList[0] ? "." + parent.classList[0] + " " : "";
    return prefix + tag + (el.classList[0] ? "." + el.classList[0] : "");
  };
  // Resolve CSS Color 4 colors in the rendering engine before alpha composition.
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  const cache = new Map();
  function rgba(color) {
    if (!cache.has(color)) {
      ctx.clearRect(0,0,1,1);
      ctx.fillStyle = color;
      ctx.fillRect(0,0,1,1);
      const [r,g,b,a] = ctx.getImageData(0,0,1,1).data;
      cache.set(color, [r,g,b,a/255]);
    }
    return cache.get(color);
  }
  const mix = (front, back) => front.slice(0,3).map((v,i) => v * front[3] + back[i] * (1 - front[3]));
  const luminance = rgb => rgb.reduce((sum, value, i) => {
    const v = value / 255;
    return sum + (v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4) * [.2126, .7152, .0722][i];
  }, 0);
  function contrast(el) {
    const layers = [];
    for (let node = el; node; node = node.parentElement) {
      const style = getComputedStyle(node);
      if (style.backgroundImage !== "none" || style.opacity !== "1" || style.mixBlendMode !== "normal") return;
      const color = rgba(style.backgroundColor);
      layers.unshift(color);
      if (color[3] === 1) break;
    }
    if (layers[0]?.[3] !== 1) return;
    const bg = layers.reduce((base,layer) => mix(layer,base), [255,255,255]);
    const pair = [luminance(bg), luminance(mix(rgba(getComputedStyle(el).color), bg))].sort((a,b) => a-b);
    return (pair[1]+.05)/(pair[0]+.05);
  }
  const viewportWidth = Math.max(document.documentElement.scrollWidth, document.body.scrollWidth);
  if (viewportWidth > innerWidth + 1) note("overflow", "viewport", viewportWidth, innerWidth);
  if (root && /DESIGN PREVIEW|操作仅在此页面生效|所有 Agent 状态已同步|OCR 入口示意/.test(root.querySelector(".previewBar,.inspector footer,.header")?.innerText ?? ""))
    note("truth", ".header", "预览或无依据的同步状态", "仅显示可核实的信息");
  if (root?.querySelector("#mobilePreview")?.closest(".preview-bar,.designBar,.topbar,.previewBar") ||
      root?.innerText.startsWith("DESIGN PREVIEW")) note("truth", ".pv-root", "设计预览栏", "真实工作台");
  const containers = ".header,.sidebar,.groupList,.inspector,#rightContent,.transcript,.composer,.composerTools,.pageScroll,.platform-report,.bubble,.rightCard,.memberRow,.memberInfo,.ui-modal,.report-query,.auth-card,.auth-form,.desktop-setup,.ui-page,.run-delivery,.report-summary,.goal-detail,.goal-pause,.goal-plan,.group-create,.server-path-picker,.ui-modal-body,.messageRefs,.run-summary";
  for (const el of [...select(containers), ...(current instanceof Element ? [current] : [])]) {
    metrics.containers++;
    if (el.scrollWidth > el.clientWidth + 2) note("overflow", label(el), el.scrollWidth, el.clientWidth);
  }
  const textTargets = [
    ".messageMeta time", ".messageMeta strong", ".messageTools button", ".runLine", ".memberInfo small", ".memberStatus",
    ".sideLink", ".groupName", ".profile small", ".group-title p", ".tabs button", ".rightTabs button", ".composerFoot",
    ".bubble p", ".bubble li", ".bubble a", ".failureNotice strong", ".eyebrow", ".tag", ".pageHeading p",
    ".report-summary dt", ".host-resources small", ".platform-report p", ".ui-form-field label", ".ui-form-hint",
    ".ui-button:not(:disabled)", ".ui-badge", ".send:not(:disabled)", ".auth-hint", ".auth-card h1", ".ui-page-heading h1",
    ".settings-radio small", ".desktop-setup-note", ".formLabel", ".messageRefs summary", ".replyExcerpt", ".replyToggle", ".run-delivery td",
    ".goal-pause strong", ".goal-pause p", ".goal-secondary", ".goal-plan p", ".goal-meta", ".goal-library small",
    ".trigger-values", ".usage-note", ".group-create label", ".group-create p", ".group-create small", ".desktop-guide-next",
    ".delivery-failed", ".messageRefs button span", ".messageRefs code", ".run-summary dt", ".run-summary p", ".currentGroupName",
    ".rightCard p", ".membersBtn", ".group-title h1", ".memberInfo strong", ".auth-error", ".server small",
  ];
  for (const el of select(textTargets.join(","))) {
    const style = getComputedStyle(el);
    const size = parseFloat(style.fontSize);
    const min = el.matches(".bubble p, .bubble li") ? (document.documentElement.dataset.reading === "small" ? 13 : 14) : 12;
    metrics.typography++;
    if (size < min) note("type", label(el), +size.toFixed(1), min);
    const ratio = contrast(el);
    if (ratio == null) { metrics.unknownBackground++; continue; }
    metrics.contrast++;
    const threshold = size >= 24 || (size >= 18.67 && Number(style.fontWeight) >= 700) ? 3 : 4.5;
    if (ratio < threshold) note("contrast", label(el), +ratio.toFixed(2), threshold);
  }
  if (matchMedia("(pointer: coarse), (max-width: 720px)").matches) {
    for (const el of select("button, summary, select, input:not([type=radio],[type=checkbox],[type=hidden])")) {
      const { width, height } = el.getBoundingClientRect();
      metrics.targets++;
      if (width < 43.99 || height < 43.99) note("touch", label(el), Math.floor(width) + "×" + Math.floor(height), "44×44");
    }
  }
  for (const el of select("button")) {
    if (!el.innerText.trim() && !el.getAttribute("aria-label") && !el.getAttribute("aria-labelledby") && !el.title)
      note("name", label(el), "无可读名称", "可见文字或可访问名称");
  }
  for (const el of select(".send,.mobileOnly.icon,.currentGroupName,.headRight button,.composer textarea,.rightTabs button,.close-groups,.modalTop button,.backToGroup")) {
    const box = el.getBoundingClientRect();
    const hit = document.elementFromPoint(box.x+box.width/2, box.y+box.height/2);
    metrics.hitTests++;
    if (!el.contains(hit)) note("obscured", label(el), hit ? label(hit) : "视口外", "中心可点击");
  }
  const transcript = current.querySelector(".transcript");
  if (transcript && transcript.clientHeight < Math.min(165, innerHeight * .3))
    note("reading-area", ".transcript", transcript.clientHeight, Math.min(165, innerHeight * .3));
  const issues = [...new Map(findings.map(row => [JSON.stringify(row), row])).values()];
  return includeMetrics ? { issues, metrics } : issues;
}
