import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { chromium } from "playwright-core";
import { withWebServer } from "./web-fixture.mjs";

async function browserLogin(origin, password) {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ serviceWorkers: "block" });
    page.setDefaultTimeout(15000);
    const errors = [];
    page.on("pageerror", error => errors.push(error.name));
    await page.route("**/*", route => new URL(route.request().url()).origin === origin
      ? route.continue() : route.abort());
    await page.goto(origin);
    await page.locator('.auth-form input[autocomplete="username"]').fill("root");
    const field = page.locator('.auth-form input[type="password"]');
    await field.waitFor();
    await field.fill(password).catch(() => { throw Error("Could not enter generated password"); });
    const [response] = await Promise.all([
      page.waitForResponse(origin + "/api/auth/login"),
      page.locator('.auth-form button[type="submit"]').click(),
    ]);
    assert.equal(response.status(), 200);
    const admin = await response.json();
    assert.equal(admin.isAdmin, true);
    assert.ok(admin.user_id && admin.token);
    await page.locator(".pv-root #app #content").first().waitFor();
    assert.deepEqual(errors, []);
    return admin;
  } finally {
    await browser.close();
  }
}

await withWebServer(async ({ start, stop, api, login }) => {
  // First anonymous visit. BR-212 administrator creation needs a separate UI flow.
  const initial = await start();
  const page = await fetch(initial, { signal: AbortSignal.timeout(10000) });
  assert.equal(page.status, 200);
  assert.match(page.headers.get("cache-control"), /no-store/);
  assert.match(await page.text(), /id="root"/);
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
  const saved = await login("root", password);
  assert.equal(saved.user_id, admin.user_id);
  assert.equal(saved.isAdmin, true);
  const session = await api("/api/auth/verify", { token });
  assert.equal(session.sub, admin.user_id);
  assert.equal(session.isAdmin, true);
  console.log("Cloud startup OK: anonymous visit, bootstrap validation, browser admin login, restart and session");
});
