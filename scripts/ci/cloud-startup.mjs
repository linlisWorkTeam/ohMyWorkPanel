import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { mkdir, readFile, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { verifyHistory } from "./personal-history.mjs";
import { verifyProfile } from "./account-profile.mjs";
import { verifyDeletedAccounts } from "./deleted-accounts.mjs";
import { verifyDisabledAccount } from "./disabled-account.mjs";
import { verifyWebAccounts } from "./web-accounts.mjs";
import { verifySessionRotation } from "./session-rotation.mjs";
import { withWebServer } from "./web-fixture.mjs";

const secret = () => randomBytes(32).toString("hex");
const setup = "/api/auth/setup";
const setupFile = dir => join(dir, "data", "web-setup-code");

async function browserLogin(origin, password, code) {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ serviceWorkers: "block" });
    page.setDefaultTimeout(15000);
    const errors = [];
    page.on("pageerror", error => errors.push(error.name));
    await page.route("**/*", route => new URL(route.request().url()).origin === origin
      ? route.continue() : route.abort());
    await page.goto(origin);
    const button = code ? page.getByRole("button", { name: "创建管理员", exact: true })
      : page.locator('.auth-form button[type="submit"]');
    const fill = async (field, value) => {
      await field.waitFor();
      await field.fill(value).catch(() => { throw Error("Could not enter temporary credentials"); });
    };
    if (code) {
      await page.setViewportSize({ width: 390, height: 840 });
      await page.getByRole("heading", { name: "设置云端管理员" }).waitFor();
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
      const label = name => page.getByLabel(name, { exact: true });
      await fill(label("设置码"), code);
      await fill(label("管理员密码"), password);
      await fill(label("确认密码"), password);
    } else {
      await page.locator('.auth-form input[autocomplete="username"]').fill("root");
      await fill(page.locator('.auth-form input[type="password"]'), password);
    }
    const [response, setupResponse] = await Promise.all([
      page.waitForResponse(origin + "/api/auth/login"),
      code && page.waitForResponse(r => r.url() === origin + setup && r.request().method() === "POST"),
      button.click(),
    ]);
    if (code) {
      assert.equal(setupResponse.status(), 200);
      assert.deepEqual(await setupResponse.json(), { required: false });
    }
    assert.equal(response.status(), 200);
    const admin = await response.json();
    assert.equal(admin.isAdmin, true);
    assert.ok(admin.user_id && admin.token);
    await page.locator(".pv-root #app #content").first().waitFor();
    const storage = await page.evaluate(() => JSON.stringify([localStorage, sessionStorage, location.href]));
    assert.ok(!storage.includes(password) && !(code && storage.includes(code)));
    assert.deepEqual(errors, []);
    return admin;
  } finally {
    await browser.close();
  }
}

await withWebServer(async ({ start, stop, api, login }) => {
  // A deployment may supply a password file after the first start.
  const initial = await start();
  const page = await fetch(initial, { signal: AbortSignal.timeout(10000) });
  assert.equal(page.status, 200);
  assert.match(page.headers.get("cache-control"), /no-store/);
  assert.match(await page.text(), /id="root"/);
  const state = await fetch(initial + setup, { signal: AbortSignal.timeout(10000) });
  assert.equal(state.status, 200);
  assert.match(state.headers.get("content-type"), /application\/json/);
  assert.match(state.headers.get("cache-control"), /no-store/);
  assert.deepEqual(await state.json(), { required: true });
  await api("/api/groups", { status: 401, label: "anonymous group list" });
  await api("/api/auth/login", { body: { username: "root", password: "root" }, status: 401 });
  await stop();

  // BR-210 / BR-211: password-file bootstrap must reject weak input, then recover.
  await start({ password: "too-short", expectInvalidPassword: true });
  await stop();
  const password = randomBytes(32).toString("hex");
  const admin = await browserLogin(await start({ password }), password);
  const token = admin.token;
  const groups = await api("/api/groups", { token });
  assert.ok(groups.some(group => group.id === "seed-group-ohmyworkpanel"));
  await stop();

  // A deployment changing its bootstrap file cannot replace an established password.
  const replacement = randomBytes(32).toString("hex");
  await start({ password: replacement });
  await api("/api/auth/login", { body: { username: "root", password: replacement }, status: 401 });
  const session = await api("/api/auth/verify", { token });
  assert.equal(session.sub, admin.user_id);
  assert.equal(session.isAdmin, true);
  const saved = await login("root", password);
  assert.equal(saved.user_id, admin.user_id);
  assert.equal(saved.isAdmin, true);
  await api("/api/auth/verify", { token, status: 401 });
  assert.deepEqual(await api(setup), { required: false });
});

for (const source of ["environment", "configuration"]) {
  await withWebServer(async ({ start, api, login, dir }) => {
    const password = secret();
    if (source === "configuration") {
      await mkdir(join(dir, "data"), { recursive: true });
      await writeFile(join(dir, "data", "web-admin.json"), JSON.stringify({ password }), { mode: 0o600 });
    }
    await start(source === "environment" ? { directPassword: password } : {});
    assert.equal((await login("root", password)).isAdmin, true);
    assert.deepEqual(await api(setup), { required: false });
    await assert.rejects(stat(setupFile(dir)), { code: "ENOENT" });
  });
}

await withWebServer(async ({ start, stop, dir }) => {
  await start({ directPassword: secret(), password: secret(), expectInvalidConfig: true });
  await stop();
  await mkdir(join(dir, "data"), { recursive: true });
  await writeFile(join(dir, "data", "web-admin.json"), JSON.stringify({ typo: secret() }), { mode: 0o600 });
  await start({ expectInvalidConfig: true });
  await assert.rejects(stat(setupFile(dir)), { code: "ENOENT" });
});

async function readCode(dir) {
  const path = setupFile(dir);
  const code = (await readFile(path, "utf8")).trim();
  assert.ok(code.length >= 32);
  if (process.platform !== "win32") assert.equal((await stat(path)).mode & 0o077, 0);
  return code;
}

await withWebServer(async ({ start, stop, api, dir, login }) => {
  await start();
  const expired = await readCode(dir);
  await stop();
  const origin = await start();
  const password = secret();
  const code = await readCode(dir);
  assert.ok(code !== expired);
  assert.deepEqual(await api(setup), { required: true });
  await api("/api/auth/register", { body: { username: "pending", password }, status: 403 });
  await api(setup, { body: { code: expired, password }, status: 403 });
  await api(setup, { body: { code, password: "short" }, status: 400 });
  assert.deepEqual(await api(setup), { required: true });
  const malformed = await fetch(origin + setup, {
    method: "POST", headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ code, password, [code]: true }), signal: AbortSignal.timeout(10000),
  });
  assert.equal(malformed.status, 400);
  const detail = await malformed.text();
  assert.ok(!detail.includes(code) && !detail.includes(password));
  const admin = await browserLogin(origin, password, code);
  assert.deepEqual(await api(setup), { required: false });
  await assert.rejects(stat(setupFile(dir)), { code: "ENOENT" });
  await stop();
  await start();
  await api(setup, { body: { code, password: secret() }, status: 409 });
  assert.deepEqual(await api(setup), { required: false });
  assert.equal((await login("root", password)).user_id, admin.user_id);
});

await withWebServer(async ({ start, dir, api, login }) => {
  const origin = await start();
  const code = await readCode(dir);
  const passwords = [secret(), secret()];
  const statuses = await Promise.all(passwords.map(async password => {
    const response = await fetch(origin + setup, {
      method: "POST", headers: { "Content-Type": "application/json" }, redirect: "error",
      body: JSON.stringify({ code, password }), signal: AbortSignal.timeout(15000),
    });
    await response.body?.cancel();
    return response.status;
  }));
  assert.deepEqual([...statuses].sort(), [200, 409]);
  assert.equal((await login("root", passwords[statuses.indexOf(200)])).isAdmin, true);
  await api("/api/auth/login", {
    body: { username: "root", password: passwords[statuses.indexOf(409)] }, status: 401,
  });
});
await verifySessionRotation();
await verifyWebAccounts();
await verifyDisabledAccount();
await verifyDeletedAccounts();
await verifyProfile();
await verifyHistory();
console.log("Cloud startup OK: configuration, setup code rotation, browser admin login, race, restart and session");
