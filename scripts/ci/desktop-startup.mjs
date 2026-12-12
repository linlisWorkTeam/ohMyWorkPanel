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
  let installed = false;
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
          { cli: "claude", label: "Claude Code CLI", present: installed },
        ] };
      case "desktop_install_cli":
        assert.equal(args.cli, "claude");
        if (calls.filter(c => c === name).length === 1) throw new Error("安装失败");
        installed = true;
        return;
      case "desktop_preview_config": {
        if (args.raw === "invalid") throw new Error("配置格式无效");
        const { agents, codex } = JSON.parse(args.raw);
        if (agents) {
          assert.equal(agents[0].adapter, "chatbot-deepseek");
          assert.ok(agents[0].apiKey === "synthetic-secret");
          return { token: "manual", changes: [{ label: "DeepSeek ChatBot", replacesKey: true }] };
        }
        return { token: "import", changes: [{ label: "Codex", model: codex.model, replacesKey: false }] };
      }
      case "desktop_confirm_config":
        assert.deepEqual(args, { token: "import" });
        return;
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
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async text => { window.copied = text; } } });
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
  assert.equal(await page.getByRole("button", { name: "安装 Claude Code CLI" }).count(), 1, "缺少 CLI 时应提供安装入口");
  assert.equal(calls.filter(c => c === "create_desktop_admin").length, 1);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  const button = name => page.getByRole("button", { name, exact: true });
  await button("Codex CLI 登录指引").click();
  await button("复制命令").click();
  await page.getByText("登录命令已复制").waitFor();
  assert.equal(await page.evaluate(() => window.copied), "codex login");
  assert.equal(await page.getByText("已登录", { exact: true }).count(), 0);
  await button("安装 Claude Code CLI").click();
  await page.getByRole("alert").waitFor();
  await button("安装 Claude Code CLI").click();
  await button("Claude Code CLI 登录指引").click();
  await page.getByText("claude auth login").waitFor();
  assert.equal(calls.filter(c => c === "desktop_install_cli").length, 2);
  assert.equal(calls.filter(c => c === "desktop_environment").length, 2);
  await button("配置 API Key").click();
  await page.getByLabel("配置对象").selectOption("chatbot-deepseek");
  await page.getByLabel("API Key", { exact: true }).fill("synthetic-secret");
  await button("预览设置").click();
  await button("确认保存").waitFor();
  assert.equal(await page.getByText(/synthetic-secret/).count(), 0);
  assert.equal(await button("完成初始化").isDisabled(), true);
  assert.equal(await button("跳过初始化").isEnabled(), true);
  await button("取消预览").click();
  await button("预览设置").waitFor();
  assert.ok(!calls.includes("desktop_confirm_config"));
  assert.ok(calls.includes("desktop_cancel_config"));
  const upload = content => page.getByLabel("选择面板配置文件").setInputFiles({
    name: "panel.json", mimeType: "application/json", buffer: Buffer.from(content),
  });
  await upload("invalid");
  await page.getByRole("alert").waitFor();
  await upload(JSON.stringify({ schemaVersion: 1, codex: { model: "model-b" } }));
  await page.getByText(/Codex · model-b · 保留原密钥/).waitFor();
  assert.ok(!calls.includes("desktop_confirm_config"));
  await button("确认保存").click();
  await page.getByText("已保存到本地面板").waitFor();
  assert.equal(calls.filter(c => c === "desktop_confirm_config").length, 1);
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
  console.log("Desktop startup OK: create admin, resume, detect, install retry, login, preview, cancel, save, complete, skip");
} finally {
  await browser.close();
}
