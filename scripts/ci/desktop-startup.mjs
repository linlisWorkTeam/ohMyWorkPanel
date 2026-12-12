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
  let confirmedClis = [];
  let codexKeySet = false;
  let botConfigured = false;
  const defaultCodexEndpoint = "https://api.openai.com/v1";
  let codexEndpoint = defaultCodexEndpoint;
  const deepseekEndpoint = "https://api.deepseek.com/v1";
  const opencodeEndpoint = "https://opencode.ai/zen/go/v1";
  const group = {
    id: "seed-group-ohmyworkpanel", name: "我的引导群", groupKind: "chat", isSystem: true,
    workspacePath: "", ownerMemberId: "owner", adminMemberId: "responder",
  };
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
        return { nodePath: "node", confirmedClis, codexKeySet, clis: [
          { cli: "codex", label: "Codex CLI", present: true },
          { cli: "claude", label: "Claude Code CLI", present: installed },
        ] };
      case "desktop_set_cli_confirmed":
        assert.ok(installed);
        assert.equal(args.cli, "claude");
        assert.equal(typeof args.confirmed, "boolean");
        confirmedClis = args.confirmed ? [args.cli] : [];
        return;
      case "desktop_install_cli":
        assert.equal(args.cli, "claude");
        if (calls.filter(c => c === name).length === 1) throw new Error("安装失败");
        installed = true;
        return;
      case "desktop_preview_config": {
        if (args.raw === "invalid") throw new Error("配置格式无效");
        const { agents, codex } = JSON.parse(args.raw);
        if (agents) {
          const { adapter, apiKey } = agents[0];
          assert.ok(apiKey === "synthetic-secret");
          if (adapter === "codex") {
            return { token: "key", changes: [{ label: "Codex", model: null, replacesKey: true, endpoint: codexEndpoint }] };
          }
          if (adapter === "chatbot-opencode-go") {
            return { token: "opencode", changes: [
              { label: "OpenCode Go ChatBot", model: null, replacesKey: true, endpoint: opencodeEndpoint },
            ] };
          }
          assert.equal(adapter, "chatbot-deepseek");
          return { token: "manual", changes: [
            { label: "DeepSeek ChatBot", model: null, replacesKey: true, endpoint: deepseekEndpoint },
          ] };
        }
        return { token: codex.apiKey ? "key" : "import", changes: [
          { label: "Codex", model: codex.model ?? null, replacesKey: Boolean(codex.apiKey), endpoint: codex.apiKey ? codexEndpoint : null },
        ] };
      }
      case "desktop_confirm_config":
        assert.ok(["manual", "key", "import"].includes(args.token));
        if (args.token === "manual") botConfigured = true;
        if (args.token === "key") codexKeySet = true;
        return;
      case "desktop_resume_setup":
        assert.ok(["chat", "empty"].includes(state.guideAccess));
        return state = { step: "environment", username: state.username };
      case "finish_desktop_setup":
        assert.equal(state.step, "environment");
        return state = { step: "ready", username: state.username,
          guideAccess: codexKeySet || confirmedClis.length ? "project" : botConfigured ? "chat" : "empty",
        };
      case "bootstrap":
        // Resuming setup after creating a chat must still open the tutorial first.
        if (codexKeySet && state.guideAccess) {
          return { groups: [{ ...group, id: "other", name: "已有聊天群", isSystem: false }, group] };
        }
        return { groups: state.guideAccess ? [group] : [] };
      case "get_group_state": {
        assert.equal(args.groupId, group.id);
        const chatbot = state.guideAccess === "chat";
        const responder = {
          id: "responder", kind: chatbot ? "chatbot" : "agent", isActive: true,
          displayName: chatbot ? "DeepSeek ChatBot" : codexKeySet ? "Codex" : "Claude",
        };
        return {
          group, runs: [], members: [{ id: "owner", kind: "user", displayName: "alice", isActive: true }, responder],
          messages: [{ id: "m1", senderMemberId: "responder", content: "欢迎来到引导群", createdAt: 1, status: "completed" }],
        };
      }
      case "send_message":
        assert.deepEqual(args.mentionMemberIds, ["responder"]);
        assert.equal(args.senderMemberId, "owner");
        assert.equal(args.groupId, group.id);
        assert.equal(args.content, "@DeepSeek ChatBot 你好");
        return;
      case "get_version_board": return { versions: [], waves: [] };
      case "list_goals": return [];
      case "get_preset_roles": return [];
      case "plugin:event|listen": return 1;
      default: return {};
    }
  });
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async text => { window.copied = text; } } });
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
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
  assert.equal(await page.getByText(/OHMYWORKPANEL_CODEX_NATIVE_AUTH/).count(), 0);
  assert.ok(await page.getByText(/原生登录/).isVisible());
  assert.equal(await page.getByText("已登录", { exact: true }).count(), 0);
  await button("安装 Claude Code CLI").click();
  await page.getByRole("alert").waitFor();
  await button("安装 Claude Code CLI").click();
  await button("Claude Code CLI 登录指引").click();
  await page.getByText("claude auth login").waitFor();
  assert.equal(calls.filter(c => c === "desktop_install_cli").length, 2);
  assert.equal(calls.filter(c => c === "desktop_environment").length, 2);
  assert.equal(await button("确认 Claude Code CLI 已登录").count(), 1, "BR-009: 安装后仍需用户确认登录");
  assert.equal(await page.getByText("已确认登录", { exact: true }).count(), 0);
  await button("确认 Claude Code CLI 已登录").click();
  const revoke = button("撤销 Claude Code CLI 登录确认");
  await revoke.waitFor();
  await page.reload();
  await revoke.click();
  await button("Claude Code CLI 登录指引").click();
  await button("确认 Claude Code CLI 已登录").click();
  await revoke.waitFor();
  assert.equal(calls.filter(c => c === "desktop_set_cli_confirmed").length, 3);
  await button("配置 API Key").click();
  await page.getByLabel("配置对象").selectOption("chatbot-deepseek");
  await page.getByLabel("API Key", { exact: true }).fill("synthetic-secret");
  await button("预览设置").click();
  await button("确认保存").waitFor();
  const endpointText = url => page.getByText(url, { exact: true });
  assert.equal(await endpointText(deepseekEndpoint).isVisible(), true, "BR-010: missing actual ChatBot key destination");
  assert.equal(await page.getByText(/synthetic-secret/).count(), 0);
  assert.equal(await button("完成初始化").isDisabled(), true);
  assert.equal(await button("跳过初始化").isEnabled(), true);
  await button("取消预览").click();
  await button("预览设置").waitFor();
  assert.ok(!calls.includes("desktop_confirm_config"));
  assert.ok(calls.includes("desktop_cancel_config"));

  async function previewManual(adapter) {
    await page.getByLabel("配置对象").selectOption(adapter);
    await page.getByLabel("API Key", { exact: true }).fill("synthetic-secret");
    await button("预览设置").click();
    await button("确认保存").waitFor();
    assert.equal(await page.getByText(/synthetic-secret/).count(), 0);
  }
  // An existing service address must be shown verbatim instead of a fixed provider hint.
  codexEndpoint = "https://gateway.invalid/services/codex/v1";
  await previewManual("codex");
  assert.ok(await endpointText(codexEndpoint).isVisible());
  assert.equal(await endpointText(defaultCodexEndpoint).count(), 0);
  assert.equal(await page.getByText(/18888/).count(), 0);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  await button("取消预览").click();
  // A missing destination must never get a client-side default or be sent for saving.
  codexEndpoint = null;
  await previewManual("codex");
  assert.ok(await button("确认保存").isDisabled());
  assert.ok(await button("取消预览").isEnabled());
  await button("取消预览").click();
  codexEndpoint = defaultCodexEndpoint;
  await previewManual("chatbot-opencode-go");
  assert.ok(await endpointText(opencodeEndpoint).isVisible());
  assert.equal(await endpointText(deepseekEndpoint).count(), 0);
  await button("取消预览").click();
  await button("预览设置").waitFor();
  assert.ok(!calls.includes("desktop_confirm_config"));
  assert.equal(codexKeySet, false);
  const upload = content => page.getByLabel("选择面板配置文件").setInputFiles({
    name: "panel.json", mimeType: "application/json", buffer: Buffer.from(content),
  });
  await upload("invalid");
  await page.getByRole("alert").waitFor();
  await upload(JSON.stringify({ schemaVersion: 1, codex: { model: "model-b" } }));
  await page.getByText(/Codex · model-b · 保留原密钥/).waitFor();
  assert.ok(await button("确认保存").isEnabled());
  assert.equal(await endpointText(defaultCodexEndpoint).count(), 0);
  assert.ok(!calls.includes("desktop_confirm_config"));
  await button("确认保存").click();
  await page.getByText("已保存到本地面板").waitFor();
  assert.equal(calls.filter(c => c === "desktop_confirm_config").length, 1);
  await revoke.waitFor();
  await page.setViewportSize({ width: 1200, height: 820 });
  failProbe = true;
  await page.reload();
  await page.getByRole("alert").waitFor();
  assert.equal(calls.includes("bootstrap"), false);
  failProbe = false;
  await page.getByRole("button", { name: "重新检测" }).click();
  await page.getByText("Codex CLI", { exact: true }).waitFor();
  await page.getByRole("button", { name: "完成初始化" }).click();
  const welcome = page.getByText("欢迎来到引导群", { exact: true });
  await welcome.waitFor();
  assert.ok(calls.indexOf("bootstrap") > calls.indexOf("finish_desktop_setup"));
  await page.getByText("引导群 · 未绑定工作目录").waitFor();
  assert.equal(await page.locator(".addMember").count(), 0);
  assert.equal(await page.getByTitle("群设置").count(), 0);
  assert.equal(await page.getByText(/Claude/).count() > 0, true);
  await button("创建项目群").click();
  assert.equal(await page.getByLabel("群类型").inputValue(), "project");
  assert.ok(!calls.includes("create_group"));
  calls.length = 0;
  await page.reload();
  await welcome.waitFor();
  assert.ok(!calls.includes("desktop_environment"));
  // Simulate another desktop installation, skipping after a failed environment probe.
  calls.length = 0;
  confirmedClis = [];
  state = { step: "environment", username: "alice" };
  failProbe = true;
  await page.reload();
  await page.getByRole("alert").waitFor();
  await page.getByRole("button", { name: "跳过初始化" }).click();
  await page.getByRole("heading", { name: "工作台暂无可用成员" }).waitFor();
  assert.equal(state.step, "ready");
  assert.ok(!calls.includes("bootstrap") && !calls.includes("get_group_state"));
  assert.equal(await page.getByTitle("创建群").count(), 0);
  failProbe = false;
  await button("继续配置").click();
  await button("配置 API Key").click();
  await page.getByLabel("配置对象").selectOption("chatbot-deepseek");
  await page.getByLabel("API Key", { exact: true }).fill("synthetic-secret");
  await button("预览设置").click();
  const countProbes = () => calls.filter(c => c === "desktop_environment").length;
  const beforeSave = countProbes();
  await button("确认保存").click();
  await page.getByText("已保存到本地面板").waitFor();
  await button("完成初始化").click();
  await welcome.waitFor();
  assert.equal(countProbes(), beforeSave + 1, "Manual save must trigger a fresh probe");
  assert.equal(await button("创建项目群").count(), 0);
  await page.getByTitle("创建群").click();
  assert.equal(await page.getByLabel("群类型").inputValue(), "chat");
  assert.equal(await page.locator('option[value="project"]').count(), 0);
  await page.keyboard.press("Escape");
  await page.getByTitle("提及成员").click();
  await button("@DeepSeek ChatBot").click();
  const draft = page.getByLabel("消息内容");
  assert.equal(await draft.inputValue(), "@DeepSeek ChatBot ");
  await draft.pressSequentially("你好");
  await draft.press("Enter");
  await page.waitForFunction(() => document.querySelector(".composer textarea")?.value === "");
  assert.equal(calls.filter(c => c === "send_message").length, 1);
  await button("继续配置").click();
  await upload(JSON.stringify({ schemaVersion: 1, codex: {
    apiKey: "synthetic-codex", baseUrl: "https://ignored.invalid",
  } }));
  await endpointText(defaultCodexEndpoint).waitFor();
  assert.equal(await page.getByText(/ignored\.invalid|synthetic-codex|18888/).count(), 0);
  assert.equal(codexKeySet, false);
  await button("确认保存").click();
  await page.getByText("已配面板密钥", { exact: true }).waitFor();
  await button("完成初始化").click();
  await welcome.waitFor();
  await button("创建项目群").waitFor();
  assert.equal(calls.filter(c => c === "desktop_resume_setup").length, 2);
  assert.ok(!calls.includes("create_group"));

  // The legacy layout must not expose member edits or archival in the guide either.
  codexKeySet = false;
  await page.setViewportSize({ width: 1800, height: 980 });
  await page.goto("http://desktop.test/?design=legacy");
  await page.getByText("引导群成员", { exact: true }).waitFor();
  assert.equal(await page.getByTitle("归档群组").count(), 0);
  assert.equal(await page.locator(".add-member-button").count(), 0);

  // Legacy installations return no guideAccess and must bypass the new empty state.
  state = { step: "ready", username: null };
  await page.goto("http://desktop.test/");
  await page.locator(".pv-root").waitFor();
  assert.deepEqual(errors, []);
  console.log("Desktop startup OK: create admin, resume, detect, install retry, confirm/revoke, endpoint preview, cancel, save, skip, empty/chat/project, resume, mention, legacy");
} finally {
  await browser.close();
}
