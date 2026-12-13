// B29/B30: exercise the built invitation page and retain the same ordinary
// user's API session across membership changes. New accounts need an invitation.
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { join } from "node:path";
import { randomBytes } from "node:crypto";
import { chromium } from "playwright-core";
import { assertNoHostConfiguration, verifySharedConfiguration } from "./invited-configuration.mjs";
import { verifyRetiredMarketing } from "./retired-marketing.mjs";
import { verifyManagerTransfer } from "./manager-transfer.mjs";
import { verifyWorkspaceSwitch } from "./workspace-switch.mjs";
import { verifyProjectDeletion } from "./project-deletion.mjs";
import { verifyArchivedSettings } from "./archived-settings.mjs";
import { compactWeb } from "./compact-web.mjs";
import { verifyArchive } from "./group-archive.mjs";
import { verifyGroupProfile } from "./group-profile.mjs";
import { verifyGroupDeparture } from "./leave-group.mjs";
import { observeEvents } from "./invite-events.mjs";
import { verifyPlatformMonitor } from "./platform-monitor.mjs";
import { verifySceneDispatch } from "./scene-dispatch.mjs";
import { verifySharedScene } from "./scene-room.mjs";
import { verifyManagerIdentity } from "./manager-identity.mjs";
import { verifyAvailability } from "./member-availability.mjs";
import { verifyMemberCatalog } from "./member-catalog.mjs";
import { verifyModelChoice } from "./member-model.mjs";
import { verifyAdapterScope } from "./adapter-scope.mjs";
import { verifyCliLimits } from "./cli-limits.mjs";
import { verifyMemberTools } from "./member-tools.mjs";
import { verifyEffort } from "./member-effort.mjs";
import { verifyCliSwitch } from "./cli-switch.mjs";
import { verifyWorkerProfiles } from "./worker-profiles.mjs";
import { verifyRemovalQueue } from "./removal-queue.mjs";
import { verifyLegacyProjects } from "./legacy-projects.mjs";
import { withWebServer } from "./web-fixture.mjs";

const secret = () => randomBytes(32).toString("hex");
const groups = "/api/groups";
const groupInput = (name) => ({ name, ownerName: "Owner", groupKind: "chat", workspacePath: "" });
const userInput = (groupId, displayName) => ({ groupId, displayName, roleDescription: "CI", kind: "user" });
const historyText = "Invitation history marker";

async function joinInBrowser(origin, link, username, password) {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.name));
    // A failed navigation can put the invitation URL into Playwright's call log.
    const response = await page.goto(origin + link.inviteUrl).catch(() => {
      throw Error("Failed to navigate to the generated invitation");
    });
    assert.equal(response.status(), 200);
    await page.getByRole("heading", { name: "加入群组" }).waitFor();
    await page.getByText(link.displayName, { exact: true }).waitFor();
    await page.getByPlaceholder("用户名").fill(username);
    await page.getByPlaceholder("密码").fill(password);
    const [signedIn] = await Promise.all([
      page.waitForResponse(origin + "/api/auth/login"),
      page.getByRole("button", { name: "登录并加入" }).click(),
    ]);
    assert.equal(signedIn.status(), 200);
    await page.getByText(historyText, { exact: true }).first().waitFor();
    assert.ok(page.url() === origin + "/", "Invite URL was not cleared");
    assert.deepEqual(errors, []);
    return (await signedIn.json()).token;
  } finally {
    await browser.close();
  }
}

async function issueAndRevokeInBrowser(origin, password, target, api) {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ serviceWorkers: "block" });
    page.setDefaultTimeout(15000);
    const errors = [];
    page.on("pageerror", e => errors.push(e.name));
    await page.route("**/*", route => new URL(route.request().url()).origin === origin
      ? route.continue() : route.abort());
    await page.goto(origin);
    await page.locator('.auth-form input[autocomplete="username"]').fill("root");
    await page.locator('.auth-form input[type="password"]').fill(password)
      .catch(() => { throw Error("Could not enter temporary credentials"); });
    const [signedIn] = await Promise.all([
      page.waitForResponse(origin + "/api/auth/login"),
      page.locator('.auth-form button[type="submit"]').click(),
    ]);
    assert.equal(signedIn.status(), 200);
    await page.locator("button.group").filter({ hasText: target.name }).first().click();
    await page.locator("main h1").filter({ hasText: target.name }).waitFor();
    await page.getByRole("button", { name: "管理邀请", exact: true }).first().click();
    const dialog = page.getByRole("dialog", { name: "管理邀请" });
    const label = "Pending invitation from UI";
    await dialog.getByLabel("显示名称", { exact: true }).fill(label);
    await dialog.getByRole("button", { name: "生成邀请", exact: true }).click();
    const receipt = dialog.getByRole("region", { name: "邀请信息" });
    const code = await receipt.getByLabel("邀请码", { exact: true }).inputValue();
    const link = await receipt.getByLabel("邀请链接", { exact: true }).inputValue();
    assert.ok(code && link === origin + "/invite/" + code);
    const path = "/api/invites/" + code;
    assert.equal((await api(path)).valid, true);
    for (const name of ["复制邀请链接", "复制邀请码"]) {
      await receipt.getByRole("button", { name, exact: true }).waitFor();
    }
    page.once("dialog", popup => popup.accept());
    const [response] = await Promise.all([
      page.waitForResponse(r => r.request().method() === "POST" && r.url().endsWith("/revoke-invite")),
      dialog.getByRole("button", { name: "撤销邀请", exact: true }).click(),
    ]);
    assert.equal(response.status(), 200);
    await receipt.waitFor({ state: "hidden" });
    assert.equal((await api(path)).valid, false);
    assert.deepEqual(errors, []);
    return (await signedIn.json()).token;
  } finally {
    await browser.close();
  }
}

async function registerByCode(origin, link, username, password) {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ serviceWorkers: "block", viewport: { width: 390, height: 844 } });
    page.setDefaultTimeout(15000);
    const errors = [];
    const writes = [];
    page.on("pageerror", error => errors.push(error.name));
    await page.route("**/*", route => new URL(route.request().url()).origin === origin
      ? route.continue() : route.abort());
    page.on("request", r => {
      if (r.method() !== "POST") return;
      const path = new URL(r.url()).pathname;
      if (path.endsWith("/accept")) writes.push("accept");
      if (path === "/api/auth/register") writes.push("register");
    });
    await page.goto(origin);
    const button = name => page.getByRole("button", { name, exact: true });
    await button("使用邀请码").waitFor();
    assert.equal(await page.getByRole("button", { name: /注册/ }).count(), 0);
    await button("使用邀请码").click();
    await page.getByLabel("邀请码", { exact: true }).fill(link.inviteToken)
      .catch(() => { throw Error("Could not enter generated invitation code"); });
    await button("预览邀请").click();
    await page.getByRole("heading", { name: "加入群组" }).waitFor();
    await page.getByText(link.displayName, { exact: true }).waitFor();
    await page.getByText(/长期有效/).first().waitFor();
    await button("注册后加入").click();
    await page.getByPlaceholder("用户名").fill(username);
    await page.getByPlaceholder("密码", { exact: true }).fill(password)
      .catch(() => { throw Error("Could not enter temporary password"); });
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    const [response] = await Promise.all([
      page.waitForResponse(origin + "/api/auth/register"), button("注册并加入").click(),
    ]);
    assert.equal(response.status(), 200);
    const auth = await response.json();
    assert.equal(auth.isAdmin, false);
    assert.ok(auth.user_id && auth.token);
    await page.getByText(historyText, { exact: true }).first().waitFor();
    assert.ok(page.url() === origin + "/");
    assert.deepEqual(writes, ["register"]);
    assert.equal(await page.getByRole("button", { name: "管理邀请", exact: true }).count(), 0);
    await page.setViewportSize({ width: 1280, height: 840 });
    const settings = page.getByTitle("设置", { exact: true }).first();
    await settings.click();
    await page.getByRole("heading", { name: "外观主题" }).waitFor();
    assert.equal(await page.getByTitle("Agent 环境", { exact: true }).count(), 0);
    assert.equal(await page.getByText("运行时偏好", { exact: true }).count(), 0);
    assert.equal(await button("保存设置").count(), 0);
    assert.deepEqual(errors, []);
    return auth;
  } finally {
    await browser.close();
  }
}

await withWebServer(async ({ start, stop, login, api, dir }) => {
  const password = secret();
  const origin = await start({ password });
  const register = "/api/auth/register";
  const uninvited = { username: "not-invited", password: secret() };
  await api(register, { body: uninvited, status: 403, label: "BR-213: no invitation" });
  await api(register, { body: { ...uninvited, inviteToken: secret() }, status: 403 });
  await api("/api/auth/login", { body: uninvited, status: 401 });
  const admin = await login("root", password);
  assert.equal(admin.isAdmin, true);
  const create = async (name) => (await api(groups, { token: admin.token, body: groupInput(name) })).group;
  const home = await create("Original group");
  const target = await create("Invitation target");
  const base = groups + "/" + target.id;
  const members = base + "/members";
  const add = (group, displayName, options) => api(groups + "/" + group.id + "/members", {
    token: admin.token, body: { ...userInput(group.id, displayName), ...options },
  });
  async function provision(username) {
    const password = secret();
    const member = await add(home, username, { loginUsername: username, loginPassword: password });
    const auth = await login(username, password);
    assert.equal(auth.isAdmin, false);
    assert.ok(auth.user_id && member.authUserId === auth.user_id);
    return { ...auth, password, memberId: member.id };
  }
  async function visible(user, ...expected) {
    const list = await api(groups, { token: user.token });
    assert.deepEqual(list.map(g => g.id).sort(), expected.map(g => g.id).sort(), "BR-215: visible groups");
  }
  const alice = await provision("alice");
  const bob = await provision("bob");
  await api(groups + "/" + home.id + "/members/" + alice.memberId, { token: admin.token, method: "DELETE" });
  await visible(alice);

  const send = (token, senderMemberId, content, status = 200) => api("/api/messages", {
    token, status, body: { groupId: target.id, senderMemberId, content, mentionMemberIds: [] },
  });
  const prior = await send(admin.token, target.ownerMemberId, historyText);
  const history = base + "/messages?beforeCreatedAt=" + (prior.message.createdAt + 1) + "&beforeId=end";
  // Simulate a previous release in the disposable database, including
  // identical search terms in two groups and after membership changes.
  const experience = "/api/experiences";
  const knowledge = experience + "?groupId=" + target.id + "&query=ci-knowledge";
  const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
  try {
    db.exec("PRAGMA busy_timeout=5000");
    for (const g of [target, home]) {
      db.prepare(`INSERT INTO experiences(id,group_id,source_member_id,title,content,tags,created_at,updated_at)
        VALUES(?,?,?,'ci-knowledge','historic note','legacy',1,1)`).run("ci-note-" + g.id, g.id, g.ownerMemberId);
    }
  } finally {
    db.close();
  }
  const deniedWrite = async (token) => {
    await api(experience + "/ci-note-" + target.id, { token, method: "DELETE", status: 403 });
    await api(experience, { token, status: 403, body: {
      groupId: target.id, title: "ci-knowledge", content: "direct edit", sourceMemberId: target.ownerMemberId,
    } });
  };
  const checkRead = async (token) => {
    const notes = await api(knowledge, { token });
    assert.deepEqual(notes.map((n) => [n.groupId, n.content]), [[target.id, "historic note"]]);
  };
  async function denied(user) {
    for (const path of [base, members, history]) {
      await api(path, { token: user.token, status: 403, label: "BR-215: denied outside target" });
    }
    await api(knowledge, { token: user.token, status: 403, label: "BR-235: knowledge outside membership" });
    await deniedWrite(user.token);
    await send(user.token, target.ownerMemberId, "Outside target", 403);
  }
  await denied(alice);
  await assertNoHostConfiguration(api, dir, alice.token, target.ownerMemberId);

  async function issue(displayName) {
    const link = await add(target, displayName, { invite: true });
    assert.ok(link.invitePending && link.inviteToken && link.inviteUrl === "/invite/" + link.inviteToken);
    const path = "/api/invites/" + link.inviteToken;
    const preview = await api(path);
    assert.equal(preview.valid, true);
    assert.equal(preview.expiresAt, 0);
    assert.equal(link.inviteExpiresAt, 0);
    assert.equal(preview.groupName, target.name);
    assert.equal(preview.displayName, displayName);
    return { ...link, path };
  }
  // Bob is a separate valid login. A failure merely due to Alice already being
  // in the group would not prove that a used invitation stopped granting access.
  async function invalid(link, label, status = 400) {
    const preview = await api(link.path);
    assert.equal(preview.valid, false, label);
    assert.ok(!preview.groupName && !preview.displayName, "Invalid preview must not disclose member or group");
    await api(link.path + "/accept", { token: bob.token, method: "POST", status, label });
    await visible(bob, home);
    await denied(bob);
  }
  const link = await issue("Invited Alice");
  await api(link.path + "/accept", { method: "POST", status: 401 });
  const previous = alice.token;
  alice.token = await joinInBrowser(origin, link, alice.username, alice.password);
  await api(groups, { token: previous, status: 401 });
  await visible(alice, target);
  const { token } = alice;
  await checkRead(token);
  await deniedWrite(token);
  await deniedWrite(admin.token);
  await checkRead(admin.token);
  const joined = (await api(members, { token })).find(m => m.id === link.id);
  assert.equal(joined?.authUserId, alice.user_id);
  assert.equal(joined.invitePending, false);
  assert.ok((await api(history, { token })).messages.some(m => m.id === prior.message.id && m.content === historyText));

  const revoke = (invitation, actor, status) => api(members + "/" + invitation.id + "/revoke-invite",
    { token: actor.token, method: "POST", status });
  await revoke(link, admin, 409);
  await visible(alice, target);
  await invalid(link, "BR-223: consumed invitation");

  const oldAdmin = admin.token;
  admin.token = await issueAndRevokeInBrowser(origin, password, target, api);
  await api(groups, { token: oldAdmin, status: 401 });
  const withdrawn = await issue("Cancelled before registration");
  await revoke(withdrawn, alice, 403);
  assert.equal((await api(withdrawn.path)).valid, true);
  assert.deepEqual(await revoke(withdrawn, admin, 200), { revoked: true });
  await revoke(withdrawn, admin, 409);
  await invalid(withdrawn, "BR-225: dedicated revocation");

  const signup = await issue("New invited member");
  // Backdate issuance without trusting the client clock. A new link must
  // still work after the old 24h deadline, while expired legacy links stay closed.
  const legacy = await issue("Old expired link");
  const aging = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
  try {
    aging.exec("PRAGMA busy_timeout=5000");
    const age = aging.prepare("UPDATE group_invites SET created_at=1, expires_at=? WHERE member_id=?");
    assert.equal(age.run(2, legacy.id).changes, 1);
    assert.equal(aging.prepare("UPDATE group_invites SET created_at=1 WHERE member_id=?").run(signup.id).changes, 1);
  } finally {
    aging.close();
  }
  await invalid(legacy, "BR-224: do not reactivate expired legacy links", 410);
  const oldMember = (await api(members, { token: admin.token })).find(m => m.id === legacy.id);
  assert.equal(oldMember?.invitePending, false);
  const newCredentials = { username: "by-code", password: secret() };
  for (const invitation of [link, withdrawn, legacy]) {
    await api(register, { body: { ...newCredentials, inviteToken: invitation.inviteToken }, status: 403 });
  }
  await api("/api/auth/login", { body: newCredentials, status: 401 });
  await api(register, { body: { username: alice.username, password: secret(), inviteToken: signup.inviteToken }, status: 409 });
  assert.equal((await api(signup.path)).valid, true, "Duplicate username must not consume an invitation");
  const created = await registerByCode(origin, signup, newCredentials.username, newCredentials.password);
  await visible(created, target);
  const bound = (await api(members, { token: created.token })).find(m => m.id === signup.id);
  assert.equal(bound?.authUserId, created.user_id);
  await api(register, { body: { ...uninvited, inviteToken: signup.inviteToken }, status: 403 });
  await api("/api/auth/login", { body: uninvited, status: 401 });
  await invalid(signup, "BR-221: code and link share a single use");
  await revoke(signup, admin, 409);
  // Both new users have distinct names. Only the invitation itself is contested.
  const contested = await issue("Registration race");
  const racers = ["first", "second"].map(name => ({ username: "racer-" + name, password: secret() }));
  const statuses = await Promise.all(racers.map(async account => {
    const response = await fetch(origin + register, {
      method: "POST", headers: { "Content-Type": "application/json" }, redirect: "error",
      body: JSON.stringify({ ...account, inviteToken: contested.inviteToken }),
      signal: AbortSignal.timeout(15000),
    });
    await response.body?.cancel();
    return response.status;
  }));
  assert.deepEqual([...statuses].sort(), [200, 403]);
  const winner = racers[statuses.indexOf(200)];
  await visible(await login(winner.username, winner.password), target);
  await api("/api/auth/login", { body: racers[statuses.indexOf(403)], status: 401 });
  await invalid(contested, "BR-223: concurrent registration");
  const unused = await issue("Withdrawn");
  await api(members + "/" + unused.id + "/purge", { token: admin.token, method: "DELETE" });
  await invalid(unused, "BR-225: withdrawn invitation");

  await api(groups, { token, body: groupInput("Forbidden"), status: 403 });
  await api(members, { token, body: { ...userInput(target.id, "Forbidden"), invite: true }, status: 403 });
  await send(token, target.ownerMemberId, "Impersonation", 403);
  assert.ok(Array.isArray(await api(base + "/goals", { token })));
  // Platform logs include run context from other groups.
  const logs = "/api/logs";
  assert.ok(Array.isArray(await api(logs, { token: admin.token })));
  const count = await api(logs + "/count", { token: admin.token });
  assert.equal(typeof count.count, "number");
  await api(logs, { token, status: 403 });
  await api(logs + "/count", { token, status: 403 });
  await api(logs, { token, method: "DELETE", status: 403 });
  await api(logs, { token: admin.token, method: "DELETE" });
  await api(base + "/goals", { token, status: 403, body: { groupId: target.id, objective: "denied" } });
  assert.deepEqual(await api(base + "/git-actions", { token }), { canManage: false, items: [] });
  for (const decision of ["approve", "reject"]) {
    await api(base + "/git-actions/not-a-ticket", { token, status: 403, body: { decision } });
  }
  const afterRemoval = await verifySharedConfiguration({ api, dir, admin, target, sender: joined.id, token, peer: created });
  const events = observeEvents(origin, token);
  const sendHome = content => api("/api/messages", {
    token: admin.token, body: {
      groupId: home.id, senderMemberId: home.ownerMemberId, content, mentionMemberIds: [],
    },
  });
  try {
    await events.ready();
    const online = async () => (await api("/api/presence", { token })).onlineUserIds;
    const heartbeat = await api("/api/presence/heartbeat", { token: bob.token, method: "POST" });
    assert.ok(!heartbeat.onlineUserIds.includes(alice.user_id));
    assert.ok(!(await online()).includes(bob.user_id));
    const hidden = await sendHome("before joining");
    const sent = await send(token, joined.id, "Joined successfully");
    assert.ok((await api(base, { token: admin.token })).messages.some(m =>
      m.id === sent.message.id && m.content === "Joined successfully" && m.senderMemberId === joined.id));

    await events.received(sent.message.id);
    events.excluded(hidden.message.id);
    const other = await add(home, "Linked Alice", { existingAuthUserId: alice.user_id });
    assert.equal(other.authUserId, alice.user_id);
    await visible(alice, target, home);
    assert.ok((await online()).includes(bob.user_id));
    await api(members + "/" + joined.id, { token: admin.token, method: "DELETE" });
    await visible(alice, home);
    await denied(alice);
    await afterRemoval();
    await send(token, joined.id, "Removed", 403);
    await api(base + "/goals", { token, status: 403 });
    await api(base + "/git-actions", { token, status: 403 });
    assert.equal((await api(groups + "/" + home.id, { token })).group.id, home.id);
    const removed = await send(admin.token, target.ownerMemberId, "after removal");
    const visibleAgain = await sendHome("still a member here");
    await events.received(visibleAgain.message.id);
    events.excluded(removed.message.id);
  } finally {
    events.close();
  }
  // Group removal and login rotation have independent lifetimes.
  await stop();
  await start();
  await visible(alice, home);
  await denied(alice);
  const returning = await login(alice.username, alice.password);
  await api(groups, { token: alice.token, status: 401 });
  assert.equal(returning.user_id, alice.user_id);
  await visible(returning, home);
  await denied(returning);
  assert.equal((await api(link.path)).valid, false);
  assert.equal((await api(unused.path)).valid, false);
  assert.equal((await api(withdrawn.path)).valid, false);
  assert.equal((await api(signup.path)).valid, false);
  assert.equal((await api(legacy.path)).valid, false);
  const reloaded = await login(newCredentials.username, newCredentials.password);
  assert.equal(reloaded.user_id, created.user_id);
  await visible(reloaded, target);
  await api(groups, { token: created.token, status: 401 });
  await visible(returning, home);
  console.log("Invite OK: closed registration, browser link and code, atomic single use, withdrawal, HTTP and live membership, presence, linked account, removal, restart");
});

await verifyLegacyProjects();
await verifyAvailability();
await verifyMemberCatalog();
await verifyModelChoice();
await verifyAdapterScope();
await verifyCliLimits();
await verifyMemberTools();
await verifyEffort();
await verifyCliSwitch();
await verifyWorkerProfiles();
await verifyRemovalQueue();
await verifyRemovalQueue({ leave: true });
await verifyRemovalQueue({ removeAgent: true });
await verifyGroupDeparture();
await verifyGroupProfile();
await verifyArchive();
await compactWeb();
await verifyArchivedSettings();
await verifyProjectDeletion();
await verifyWorkspaceSwitch();
await verifyManagerTransfer();
await verifyManagerIdentity();
await verifySharedScene();
await verifySceneDispatch();
await verifyPlatformMonitor();
await verifyRetiredMarketing();
await verifyRemovalQueue({ removeAgent: true, purge: true });
