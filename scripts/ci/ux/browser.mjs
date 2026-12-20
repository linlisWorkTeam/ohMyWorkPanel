import { webFixture } from "./web.mjs";
import { scenario, now } from "./fixture.mjs";

// Software sRGB rendering avoids GPU and tile scheduling noise around curved
// borders. Keep the same settings in the real journeys and seeded regression tests.
export const chromiumOptions = {
  args: ["--disable-gpu", "--force-color-profile=srgb", "--disable-partial-raster", "--num-raster-threads=1"],
};

export async function openWorkbench(browser, bundle, { width = 1440, height = 900, dark = false, kind = "chat",
  touch = width <= 720, video, web = false } = {}) {
  const context = await browser.newContext({
    viewport: { width, height }, deviceScaleFactor: 1, reducedMotion: "reduce",
    timezoneId: "Asia/Shanghai", locale: "zh-CN", colorScheme: dark ? "dark" : "light",
    hasTouch: touch, recordVideo: video, serviceWorkers: "block",
  });
  const page = await context.newPage();
  page.setDefaultTimeout(5000);
  const model = web ? webFixture(kind) : scenario(kind);
  const origin = web ? "http://workspace.test" : "http://desktop.test";
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await context.route("**/*", route => {
    const target = new URL(route.request().url());
    const file = target.pathname === "/" ? "index.html" : target.pathname.slice(1);
    if (target.origin === origin && bundle.has(file)) return route.fulfill(bundle.get(file));
    if (web && target.origin === origin && target.pathname.startsWith("/api/")) {
      try {
        const reply = model.respond(route.request().method(), target.pathname);
        return route.fulfill(reply?.httpStatus ? { status: reply.httpStatus, json: {} } : { json: reply });
      }
      catch (err) { errors.push(err.message); return route.fulfill({ status: 500, json: {} }); }
    }
    errors.push("Unexpected request " + target.origin);
    return route.abort();
  });
  await page.clock.setFixedTime(now);
  await context.routeWebSocket("**/*", ws => {
    if (!web || new URL(ws.url()).pathname !== "/ws") errors.push("Unexpected socket");
  });
  if (!web && kind !== "catalogue") await installDesktop(page, model, errors);
  try {
    await page.goto(origin);
    await page.locator(kind === "catalogue" ? ".ui-catalogue" : kind === "cloud" ? ".cloud-startup" : web ? ".auth-form" : kind === "setup" ? "h1" : ".pv-root .transcript").waitFor();
    await settle(page);
  } catch (e) {
    await context.close();
    throw new Error([e.message, ...errors].join("\n"));
  }
  return { context, page, model, errors };
}

async function installDesktop(page, model, errors) {
  await page.exposeFunction("desktopInvoke", (name, args) => {
    try { return model.invoke(name, args); }
    catch (e) {
      if (e.message !== "合成回执暂不可用") errors.push(e.message);
      throw e;
    }
  });
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async value => { window.copied = value; } } });
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
    const callbacks = new Map();
    let nextId = 1;
    window.__TAURI_INTERNALS__ = {
      invoke(name, args) {
        if (name === "plugin:event|listen" && args.event === "chat-event") {
          window.emitChat = payload => callbacks.get(args.handler)({ payload });
        }
        return window.desktopInvoke(name, args);
      },
      transformCallback(cb) { callbacks.set(nextId, cb); return nextId++; },
      unregisterCallback(id) { callbacks.delete(id); },
    };
  });
}

export async function settle(page) {
  await page.evaluate(async () => {
    await document.fonts.ready;
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  });
}
