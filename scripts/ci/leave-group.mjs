// BR-254. Keep one independent event listener alive through both layouts.
// The last group disappears without logging the account out.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { chromium } from "playwright-core";
import { observeEvents } from "./invite-events.mjs";
import { withWebServer } from "./web-fixture.mjs";

const groups = "/api/groups";
const button = (page, name) => page.getByRole("button", { name, exact: true });
const secret = () => randomBytes(32).toString("hex");

export async function verifyGroupDeparture() {
  await withWebServer(async ({ api, login, start, stop }) => {
    const pass = secret();
    const origin = await start({ password: pass });
    const { token } = await login("root", pass);
    const username = "leaving";
    const password = secret();
    let identity;
    async function provision(name) {
      const { group } = await api(groups, { token, body: {
        ownerName: "Owner", groupKind: "chat", workspacePath: "", name,
      } });
      const base = groups + "/" + group.id;
      const member = await api(base + "/members", { token, body: {
        groupId: group.id, kind: "user", displayName: username, roleDescription: "CI",
        ...(identity ? { existingAuthUserId: identity } : { loginUsername: username, loginPassword: password }),
      } });
      identity ??= member.authUserId;
      const post = async content => (await api("/api/messages", { token, body: {
        groupId: group.id, senderMemberId: group.ownerMemberId, content, mentionMemberIds: [],
      } })).message.id;
      await post(name + " private note");
      return { name, group, base, post, leave: base + "/leave" };
    }
    const a = await provision("Departure-A");
    const b = await provision("Departure-B");
    await api(a.leave, { token, body: {}, status: 403 });
    const browser = await chromium.launch();
    let events, guest;
    const errors = [];
    try {
      const page = await browser.newPage({ serviceWorkers: "block", viewport: { width: 1800, height: 980 } });
      page.setDefaultTimeout(15000);
      page.on("pageerror", e => errors.push(e.name));
      page.on("request", request => {
        const path = new URL(request.url()).pathname;
        if (path === "/api/logs" || path === "/api/admin/accounts") errors.push("Unexpected admin request");
      });
      await page.route("**/*", route => new URL(route.request().url()).origin === origin
        ? route.continue() : route.abort());
      await page.goto(origin);
      await page.locator('.auth-form input[autocomplete="username"]').fill(username);
      await page.locator('.auth-form input[type="password"]').fill(password)
        .catch(() => { throw Error("Could not enter temporary password"); });
      const [response] = await Promise.all([
        page.waitForResponse(origin + "/api/auth/login"),
        page.locator('.auth-form button[type="submit"]').click(),
      ]);
      assert.equal(response.status(), 200);
      guest = (await response.json()).token;
      events = observeEvents(origin, guest);
      await events.ready();
      const leave = async item => {
        const launch = button(page, "退出本群");
        if (item === b && !await launch.isVisible()) await button(page, "成员 / Agent 面板").click();
        await launch.click();
        const dialog = page.getByRole("dialog", { name: "退出本群", exact: true });
        await button(dialog, "取消").click();
        await api(item.base, { token: guest });
        await launch.click();
        const [left] = await Promise.all([
          page.waitForResponse(origin + item.leave),
          button(dialog, "确认退出").click(),
        ]);
        assert.equal(left.status(), 200);
        await dialog.waitFor({ state: "detached" });
        await api(item.base, { token: guest, status: 403 });
        await api(item.leave, { token: guest, body: {}, status: 403 });
        await page.getByText(item.name + " private note", { exact: true }).first().waitFor({ state: "hidden" });
      };
      await page.locator("button.group").filter({ hasText: a.name }).first().click();
      await page.getByText(a.name + " private note", { exact: true }).first().waitFor();
      assert.equal(await page.getByTitle("可观测", { exact: true }).count(), 0);
      await api(a.leave, { token: guest, body: { memberId: a.group.ownerMemberId }, status: 400 });
      await leave(a);
      await page.getByText(b.name + " private note", { exact: true }).first().waitFor();
      const forbidden = await a.post("invisible event");
      await events.received(await b.post("visible barrier"));
      events.excluded(forbidden);
      assert.deepEqual((await api(groups, { token: guest })).map(g => g.id), [b.group.id]);
      // Startup must revalidate the role even when a previous tab cached administrator UI.
      await page.evaluate(() => localStorage.setItem("ohmyworkpanel_auth_user",
        JSON.stringify({ userId: "stale", username: "root", isAdmin: true })));
      await page.goto(origin + "/?design=legacy");
      await page.getByText(b.name + " private note", { exact: true }).first().waitFor();
      assert.equal(await button(page, "Agent 配置").count(), 0);
      await leave(b);
      await page.getByText("暂未加入任何群", { exact: true }).waitFor();
      await button(page, "个人设置").click();
      await page.getByRole("region", { name: "我的账号" }).waitFor();
      assert.equal(await page.getByRole("region", { name: "账号管理" }).count(), 0);
      assert.deepEqual(errors, []);
    } finally {
      events?.close();
      await browser.close();
    }
    await stop();
    await start();
    assert.deepEqual(await api(groups, { token: guest }), []);
    for (const item of [a, b]) {
      await api(item.base, { token: guest, status: 403 });
      const history = await api(item.base, { token });
      assert.ok(history.messages.some(m => m.content === item.name + " private note"));
    }
    console.log("Departure OK: both layouts, cancel, old socket, personal settings, history and restart");
  });
}
