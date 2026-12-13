// BR-245/248/249/255. Verify irreversible account closure with temporary
// users only. Old group authorship must survive in both API and rendered chat.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { chromium } from "playwright-core";
import { withWebServer } from "./web-fixture.mjs";

const secret = () => randomBytes(32).toString("hex");
const groups = "/api/groups";
const directory = "/api/admin/accounts";
const close = "/api/account/close";
const loginPath = "/api/auth/login";
const button = (page, name) => page.getByRole("button", { name, exact: true });
const fill = async (locator, value) => {
  await locator.waitFor();
  await locator.fill(value).catch(() => { throw Error("Unable to fill temporary credentials"); });
};

export async function verifyDeletedAccounts() {
  await withWebServer(async ({ api, start, login, stop }) => {
    const root = { username: "root", password: secret() };
    let origin = await start({ password: root.password });
    const initial = await login(root.username, root.password);
    const { group } = await api(groups, {
      token: initial.token, body: { name: "Archive", ownerName: "Owner", groupKind: "chat", workspacePath: "" },
    });
    const base = groups + "/" + group.id;
    const add = async (username, displayName) => {
      const password = secret();
      const member = await api(base + "/members", {
        token: initial.token, body: {
          groupId: group.id, displayName, kind: "user", roleDescription: "CI",
          loginUsername: username, loginPassword: password,
        },
      });
      const { token, user_id } = await login(username, password);
      const content = "History by " + username;
      const result = await api("/api/messages", {
        token, body: { groupId: group.id, senderMemberId: member.id, content, mentionMemberIds: [] },
      });
      return { username, password, displayName, member: member.id, token, user_id, content,
        target: directory + "/" + user_id, message: result.message.id };
    };
    const managed = await add("managed", "保留甲");
    const self = await add("voluntary", "保留乙");
    const reader = await add("reader", "读者");
    const remove = managed.target + "/delete";
    const body = { username: managed.username };
    await api(remove, { token: reader.token, body, status: 403, label: "BR-245 ordinary user" });
    await api(remove, { token: initial.token, body: { username: self.username }, status: 400 });
    await api(close, { token: self.token, body: { currentPassword: secret() }, status: 400 });
    await api(close, { token: initial.token, body: { currentPassword: root.password }, status: 409 });
    await api(base, { token: managed.token });
    await api(base, { token: self.token });

    const browser = await chromium.launch();
    const errors = [];
    async function open(person) {
      const page = await browser.newPage({ serviceWorkers: "block" });
      page.setDefaultTimeout(15000);
      page.on("pageerror", e => errors.push(e.name));
      await page.route("**/*", route => new URL(route.request().url()).origin === origin
        ? route.continue() : route.abort());
      await page.goto(origin);
      await fill(page.locator('.auth-form input[autocomplete="username"]'), person.username);
      await fill(page.locator('.auth-form input[type="password"]'), person.password);
      const [response] = await Promise.all([
        page.waitForResponse(origin + loginPath),
        page.locator('.auth-form button[type="submit"]').click(),
      ]);
      assert.equal(response.status(), 200);
      person.token = (await response.json()).token;
      await page.getByTitle("设置", { exact: true }).waitFor();
      return page;
    }
    try {
      const observer = await open(reader);
      const author = await open(managed);
      const user = await open(self);
      const admin = await open(root);
      const message = person => observer.locator("article.message").filter({ hasText: person.content });
      for (const person of [managed, self]) {
        await message(person).getByText(person.displayName, { exact: true }).waitFor();
      }
      await admin.getByTitle("设置", { exact: true }).click();
      const row = admin.getByRole("article", { name: managed.username, exact: true });
      await button(row, "删除账号").click();
      const dialog = admin.getByRole("dialog", { name: "删除账号", exact: true });
      await button(dialog, "取消").click();
      await api(base, { token: managed.token });
      await button(row, "删除账号").click();
      await fill(dialog.getByLabel("确认用户名", { exact: true }), managed.username);
      const [deleted] = await Promise.all([
        admin.waitForResponse(origin + remove),
        button(dialog, "确认删除").click(),
      ]);
      assert.equal(deleted.status(), 200);
      await row.waitFor({ state: "detached" });
      await author.locator('.auth-form input[autocomplete="username"]').waitFor();
      await user.getByTitle("设置", { exact: true }).click();
      await button(user, "注销账号").click();
      const own = user.getByRole("dialog", { name: "注销账号", exact: true });
      await fill(own.getByLabel("当前密码", { exact: true }), self.password);
      await button(own, "确认注销").click();
      await user.locator('.auth-form input[autocomplete="username"]').waitFor();
      for (const person of [managed, self]) {
        await message(person).getByText(person.displayName + "（已删除）", { exact: true }).waitFor();
        await api(groups, { token: person.token, status: 401 });
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await stop();
    await start();
    const history = await api(base, { token: reader.token });
    const list = await api(directory, { token: root.token });
    for (const user of [managed, self]) {
      assert.ok(!list.some(row => row.id === user.user_id));
      const post = history.messages.find(m => m.id === user.message);
      assert.ok(post?.content === user.content && post.senderMemberId === user.member);
      const member = history.members.find(m => m.id === user.member);
      assert.equal(member?.displayName, user.displayName + "（已删除）");
      assert.equal(member.isActive, false);
      await api(loginPath, { body: { username: user.username, password: user.password }, status: 401 });
      await api(user.target + "/enabled", { token: root.token, body: { enabled: true }, status: 404 });
      await api(user.target + "/password", { token: root.token, body: { newPassword: secret() }, status: 404 });
    }
    console.log("Account closure OK: admin deletion, self-service, live history, no reactivation after restart");
  });
}
