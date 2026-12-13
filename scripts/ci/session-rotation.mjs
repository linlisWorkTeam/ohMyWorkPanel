// BR-239/240. Hold an idle WebSocket as well as a signed-in browser. No
// business event is sent to prompt disconnection after the second login.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { chromium } from "playwright-core";
import { withWebServer } from "./web-fixture.mjs";

function connect(origin, token) {
  const url = new URL("/ws", origin);
  url.protocol = "ws:";
  url.searchParams.set("token", token);
  return new WebSocket(url);
}

function nextEvent(socket, kind) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error("Expected session socket " + kind)), 10000);
    timer.unref();
    socket.addEventListener(kind, event => {
      clearTimeout(timer);
      resolve(event);
    }, { once: true });
  });
}

export async function verifySessionRotation() {
  await withWebServer(async ({ start, stop, api, login }) => {
    const password = randomBytes(32).toString("hex");
    const origin = await start({ password });
    const browser = await chromium.launch();
    let socket, denied, current;
    let first, second;
    try {
      const page = await browser.newPage({ serviceWorkers: "block" });
      page.setDefaultTimeout(15000);
      await page.route("**/*", route => new URL(route.request().url()).origin === origin
        ? route.continue() : route.abort());
      await page.goto(origin);
      const username = page.locator('.auth-form input[autocomplete="username"]');
      await username.fill("root");
      await page.locator('.auth-form input[type="password"]').fill(password)
        .catch(() => { throw Error("Failed to enter temporary credentials"); });
      const [response] = await Promise.all([
        page.waitForResponse(origin + "/api/auth/login"),
        page.locator('.auth-form button[type="submit"]').click(),
      ]);
      assert.equal(response.status(), 200);
      first = await response.json();
      const workspace = page.locator(".pv-root #app #content").first();
      await workspace.waitFor();
      socket = connect(origin, first.token);
      const initial = await nextEvent(socket, "message");
      assert.equal(JSON.parse(initial.data).kind, "presence_snapshot");
      await api("/api/auth/login", { body: { username: "root", password: "incorrect" }, status: 401 });
      await api("/api/groups", { token: first.token });
      assert.equal(socket.readyState, WebSocket.OPEN);
      const closed = nextEvent(socket, "close");
      closed.catch(() => {});
      second = await login("root", password);
      assert.equal(first.user_id, second.user_id);
      await api("/api/groups", { token: first.token, status: 401, label: "BR-240 previous login" });
      assert.ok(first.token !== second.token, "new login must get a distinct session");
      assert.equal((await closed).code, 4001);
      await username.waitFor();
      await workspace.waitFor({ state: "detached" });
      await api("/api/groups?token=" + first.token, { status: 401, label: "BR-240 old query" });
      denied = connect(origin, first.token);
      const outcome = await Promise.race(["open", "error"].map(kind =>
        nextEvent(denied, kind).then(() => kind)));
      assert.equal(outcome, "error");
      current = connect(origin, second.token);
      assert.equal(JSON.parse((await nextEvent(current, "message")).data).kind, "presence_snapshot");
    } finally {
      socket?.close();
      denied?.close();
      current?.close();
      await browser.close();
    }
    await stop();
    await start();
    await api("/api/groups", { token: first.token, status: 401 });
    const verified = await api("/api/auth/verify", { token: second.token });
    assert.equal(verified.sub, second.user_id);
    console.log("Session rotation OK: failed login, HTTP, idle socket, browser, fresh socket and restart");
  });
}
