// BR-241/242/244/251/252. Use independently authenticated people. Never
// return credentials, request bodies or response payloads in test failures.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { chromium } from "playwright-core";
import { withWebServer } from "./web-fixture.mjs";

const secret = () => randomBytes(32).toString("hex");
const accounts = "/api/admin/accounts";
const change = "/api/account/password";
const loginPath = "/api/auth/login";
const groups = "/api/groups";

export async function verifyWebAccounts() {
  await withWebServer(async ({ start, stop, login, api }) => {
    const password = secret();
    await start({ password });
    const root = await login("root", password);
    const token = root.token;
    const { group } = await api(groups, {
      token, body: { name: "Accounts", ownerName: "Owner", groupKind: "chat", workspacePath: "" },
    });
    const members = groups + "/" + group.id + "/members";
    async function provision(username) {
      const password = secret();
      const member = await api(members, {
        token, body: {
          groupId: group.id, kind: "user", displayName: username, roleDescription: "CI",
          loginUsername: username, loginPassword: password,
        },
      });
      const auth = await login(username, password);
      return { username, password, memberId: member.id, ...auth };
    }
    const user = await provision("visitor");
    const former = await provision("former");
    await api(members + "/" + former.memberId, { method: "DELETE", token });
    await api(accounts, { token: user.token, status: 403, label: "BR-241 private list" });
    const list = async () => {
      const all = await api(accounts, { token });
      for (const item of all) {
        assert.deepEqual(Object.keys(item).sort(), ["disabled", "id", "isAdmin", "isSelf", "online", "username"]);
      }
      assert.deepEqual(all.map(u => u.username).sort(), ["former", "root", "visitor"]);
      assert.ok(all.some(u => u.id === root.user_id && u.isAdmin && u.isSelf));
      assert.ok(all.some(u => u.id === former.user_id && !u.isSelf && !u.isAdmin));
      return all.find(u => u.id === user.user_id);
    };
    assert.equal((await list()).online, false);
    assert.equal((await list()).disabled, false);
    const adminPath = id => accounts + "/" + id;
    const target = adminPath(user.user_id);
    const update = { newPassword: secret() };
    for (const [suffix, body] of [["/password", update], ["/logout", {}]]) {
      await api(target + suffix, { token: former.token, body, status: 403 });
      await api(adminPath(root.user_id) + suffix, { token, body, status: 400 });
      await api(adminPath("missing") + suffix, { token, body, status: 404 });
    }
    await api(target + "/password", { token, body: { newPassword: "short" }, status: 400 });
    await api(adminPath(former.user_id) + "/logout", { token, body: {} });
    await api(groups, { token: former.token, status: 401, label: "BR-244 offline logout" });
    await api(groups, { token: user.token });
    const reset = secret();
    const next = secret();
    await api(change, {
      token: user.token, body: { currentPassword: secret(), newPassword: reset }, status: 400,
    });
    await api(change, {
      token: user.token, body: { currentPassword: user.password, newPassword: " ".repeat(20) }, status: 400,
    });
    await api("/api/presence/heartbeat", { token: user.token, method: "POST" });
    assert.equal((await list()).online, true);
    await api(target + "/password", { token, body: { newPassword: reset } });
    await api(groups, { token: user.token, label: "BR-251 reset preserves login" });
    const rejected = password => api(loginPath, { body: { username: user.username, password }, status: 401 });
    await rejected(user.password);
    await api(change, {
      token: user.token, body: { currentPassword: reset, newPassword: next },
    });
    await rejected(reset);
    await api(groups, { token: user.token, label: "BR-252 own login" });
    await api(target + "/logout", { token, body: {} });
    assert.equal((await list()).online, false);
    await api(groups, { token: user.token, status: 401 });
    const fresh = await login(user.username, next);
    await api(groups, { token: fresh.token });
    await api(target + "/logout", { token, body: {} });
    await stop();
    const origin = await start();
    await api(groups, { token: fresh.token, status: 401 });
    await api(groups, { token });
    const signedIn = await login(user.username, next);
    assert.equal(signedIn.user_id, user.user_id);
    const final = await exerciseBrowser(origin, password, { ...user, password: next }, api);
    await rejected(next);
    assert.equal((await login(user.username, final)).user_id, user.user_id);
    console.log("Accounts OK: settings in both layouts, admin scope, credential changes, active and offline revocation, restart");
  });
}

async function exerciseBrowser(origin, password, visitor, api) {
  const browser = await chromium.launch();
  const errors = [];
  try {
    async function open(username, pass, legacy) {
      const page = await browser.newPage({ serviceWorkers: "block" });
      page.setDefaultTimeout(15000);
      page.on("pageerror", e => errors.push(e.name));
      page.on("request", req => {
        if (new URL(req.url()).pathname === accounts && legacy) errors.push("unprivileged list");
      });
      await page.route("**/*", route => new URL(route.request().url()).origin === origin
        ? route.continue() : route.abort());
      await page.goto(origin + (legacy ? "/?design=legacy" : "/"));
      await page.locator('.auth-form input[autocomplete="username"]').fill(username);
      await fill(page.locator('.auth-form input[type="password"]'), pass);
      const [response] = await Promise.all([
        page.waitForResponse(origin + loginPath),
        page.locator('.auth-form button[type="submit"]').click(),
      ]);
      assert.equal(response.status(), 200);
      if (legacy) await page.getByRole("button", { name: "设置", exact: true }).click();
      else await page.getByTitle("设置", { exact: true }).click();
      await button(page, "修改密码").waitFor();
      return { page, token: (await response.json()).token };
    }
    const fill = async (field, value) => {
      await field.waitFor();
      await field.fill(value).catch(() => { throw Error("Unable to enter temporary password"); });
    };
    const button = (scope, name) => scope.getByRole("button", { name, exact: true });
    const admin = await open("root", password, false);
    const user = await open(visitor.username, visitor.password, true);
    const region = page => page.getByRole("region", { name: "账号管理" });
    assert.equal(await region(user.page).count(), 0);
    const row = region(admin.page).getByRole("article", { name: visitor.username, exact: true });
    // Rendering settings does not guarantee the independent socket has finished
    // opening. Wait for server presence before asking the UI for its snapshot.
    const deadline = performance.now() + 15000;
    while (!(await api(accounts, { token: admin.token })).some(a => a.id === visitor.user_id && a.online)) {
      assert.ok(performance.now() < deadline, "Expected browser presence");
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    await button(region(admin.page), "刷新账号").click();
    await row.getByText("在线", { exact: true }).waitFor();
    const endpoint = accounts + "/" + visitor.user_id;
    async function confirm(dialog, page, action, path) {
      const [response] = await Promise.all([
        page.waitForResponse(r => r.url() === origin + path && r.request().method() === "POST"),
        button(dialog, action).click(),
      ]);
      assert.equal(response.status(), 200);
      await dialog.waitFor({ state: "hidden" });
    }
    async function edit(owner, name, start, action, path, previous) {
      const next = secret();
      await button(start, name).click();
      const dialog = owner.page.getByRole("dialog", { name, exact: true });
      const field = label => dialog.getByLabel(label, { exact: true });
      if (previous) await fill(field("当前密码"), previous);
      await fill(field("新密码"), next);
      await fill(field("确认新密码"), next);
      await confirm(dialog, owner.page, action, path);
      const storage = await owner.page.evaluate(() => JSON.stringify([localStorage, sessionStorage]));
      assert.ok(!storage.includes(next) && (!previous || !storage.includes(previous)));
      await api(groups, { token: user.token, label: "web password change preserves login" });
      return next;
    }
    const reset = await edit(admin, "重置密码", row, "确认重置", endpoint + "/password");
    const final = await edit(user, "修改密码", user.page, "确认修改", change, reset);
    await button(row, "强制登出").click();
    const dialog = admin.page.getByRole("dialog", { name: "强制登出", exact: true });
    await confirm(dialog, admin.page, "确认登出", endpoint + "/logout");
    await user.page.locator('.auth-form input[autocomplete="username"]').waitFor();
    await api(groups, { token: user.token, status: 401 });
    await api(groups, { token: admin.token });
    await row.getByText("离线", { exact: true }).waitFor();
    const enablePath = endpoint + "/enabled";
    await button(row, "禁用账号").click();
    const disable = admin.page.getByRole("dialog", { name: "禁用账号", exact: true });
    await button(disable, "取消").click();
    await disable.waitFor({ state: "hidden" });
    const second = await open(visitor.username, final, true);
    await button(row, "禁用账号").click();
    await confirm(disable, admin.page, "确认禁用", enablePath);
    await row.getByText("已禁用", { exact: true }).waitFor();
    await second.page.locator('.auth-form input[autocomplete="username"]').waitFor();
    await api(groups, { token: second.token, status: 401 });
    await api(loginPath, { body: { username: visitor.username, password: final }, status: 401 });
    await button(row, "启用账号").click();
    const enable = admin.page.getByRole("dialog", { name: "启用账号", exact: true });
    await confirm(enable, admin.page, "确认启用", enablePath);
    await button(row, "禁用账号").waitFor();
    await api(groups, { token: second.token, status: 401 });
    assert.deepEqual(errors, []);
    return final;
  } finally {
    await browser.close();
  }
}
