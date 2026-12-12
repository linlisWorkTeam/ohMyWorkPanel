// Exercise the production desktop bundle with a deterministic Tauri transport.
// SQLite transitions are covered by accounts::desktop tests, not by this fake.
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { chromium } from "playwright-core";

const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 390, height: 740 } });
  page.setDefaultTimeout(7000);
  const calls = [];
  const errors = [];
  let state = { step: "admin" };
  let failProbe = false;
  page.on("pageerror", (error) => errors.push(error.message));
  await page.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== "http://desktop.test") return route.abort();
    const name = url.pathname === "/" ? "index.html" : url.pathname.slice(1);
    if (!/^(index\.html|assets\/[\w.-]+)$/.test(name)) return route.abort();
    return route.fulfill({ path: resolve("dist", name) });
  });
  await page.exposeFunction("desktopInvoke", async (name, args) => {
    calls.push(name);
    switch (name) {
      case "desktop_startup": return state;
      case "create_desktop_admin":
        assert.equal(state.step, "admin");
        assert.equal(args.username, "alice");
        assert.equal(args.password, "test-local-passphrase");
        return state = { step: "environment", username: args.username };
      case "desktop_environment":
        if (failProbe) throw new Error("检测暂不可用");
        return { nodePath: "node", clis: [
          { cli: "codex", label: "Codex CLI", present: true },
          { cli: "claude", label: "Claude Code CLI", present: false },
        ] };
      case "finish_desktop_setup":
        assert.equal(state.step, "environment");
        return state = { step: "ready", username: state.username };
      case "bootstrap": return { groups: [] };
      case "get_preset_roles": return [];
      case "plugin:event|listen": return 1;
      default: return {};
    }
  });
  await page.addInitScript(() => {
    window.__TAURI_INTERNALS__ = {
      invoke: window.desktopInvoke,
      transformCallback: () => 1,
      unregisterCallback() {},
    };
  });
  await page.goto("http://desktop.test/");
  await page.locator("h1, .pv-root").first().waitFor();
  assert.equal(calls.includes("bootstrap"), false, "BR-002: desktop bootstrapped before local admin creation");
  await page.getByRole("heading", { name: "创建本地管理员" }).waitFor();
  assert.equal(await page.getByText("跳过初始化").count(), 0);
  await page.getByLabel("用户名").fill("alice");
  await page.getByLabel("设置密码").fill("test-local-passphrase");
  await page.getByLabel("确认密码").fill("test-wrong-passphrase");
  await page.getByRole("button", { name: "创建管理员" }).click();
  await page.getByRole("alert").waitFor();
  assert.equal(calls.includes("create_desktop_admin"), false);
  await page.getByLabel("确认密码").fill("test-local-passphrase");
  await page.getByRole("button", { name: "创建管理员" }).click();
  await page.getByText("Codex CLI", { exact: true }).waitFor();
  await page.getByText("未检测到", { exact: true }).waitFor();
  assert.equal(calls.filter(c => c === "create_desktop_admin").length, 1);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  await page.setViewportSize({ width: 1200, height: 820 });
  failProbe = true;
  await page.reload();
  await page.getByRole("alert").waitFor();
  assert.equal(calls.includes("bootstrap"), false);
  failProbe = false;
  await page.getByRole("button", { name: "重新检测" }).click();
  await page.getByText("Codex CLI", { exact: true }).waitFor();
  await page.getByRole("button", { name: "完成初始化" }).click();
  await page.locator(".pv-root").waitFor();
  assert.ok(calls.indexOf("bootstrap") > calls.indexOf("finish_desktop_setup"));
  calls.length = 0;
  await page.reload();
  await page.locator(".pv-root").waitFor();
  assert.ok(!calls.includes("desktop_environment"));
  state = { step: "environment", username: "alice" };
  failProbe = true;
  await page.reload();
  await page.getByRole("alert").waitFor();
  await page.getByRole("button", { name: "跳过初始化" }).click();
  await page.locator(".pv-root").waitFor();
  assert.equal(state.step, "ready");
  assert.deepEqual(errors, []);
  console.log("Desktop startup OK: create admin, resume, detect, retry, complete, skip");
} finally {
  await browser.close();
}
