import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const binary = resolve(process.argv[2]);
const web = resolve(process.argv[3]);
const tmp = await mkdtemp(join(tmpdir(), "panel-smoke-"));
const password = randomBytes(32).toString("hex");
const passwordFile = join(tmp, "bootstrap");
const groupId = "seed-group-ohmyworkpanel";
const group = "/api/groups/" + groupId;
let server, origin, browser;

async function start(bootstrap) {
  const env = {
    ...Object.fromEntries(Object.entries(process.env).filter(([key]) =>
      !key.startsWith("OHMYWORKPANEL_"))),
    OHMYWORKPANEL_LOOPBACK_ONLY: "1",
    OHMYWORKPANEL_PORT: "0",
    OHMYWORKPANEL_CODEX_PROXY_PORT: "0",
    OHMYWORKPANEL_WEB_DIST: web,
    OHMYWORKPANEL_DATA_DIR: join(tmp, "data"),
  };
  if (bootstrap) env.OHMYWORKPANEL_ADMIN_PASSWORD_FILE = passwordFile;
  server = spawn(binary, [], { cwd: tmp, env, windowsHide: true, stdio: ["ignore", "pipe", "inherit"] });
  await once(server, "spawn");
  const lines = createInterface({ input: server.stdout });
  const timeout = setTimeout(() => server.kill(), 30000);
  try {
    for await (const line of lines) {
      const match = line.match(/^ohMyWorkPanel Web Server -> (http:\/\/127\.0\.0\.1:\d+)$/);
      if (match) return match[1];
    }
    throw Error("Server exited before binding loopback");
  } finally {
    clearTimeout(timeout);
    server.stdout.resume();
  }
}

async function stop() {
  if (server?.pid && server.exitCode === null && server.signalCode === null) {
    const exited = once(server, "exit");
    server.kill();
    await exited;
  }
}

async function api(path, { token, body, status = 200 } = {}) {
  const response = await fetch(origin + path, {
    method: body ? "POST" : "GET",
    headers: {
      "Content-Type": "application/json",
      ...(token && { Authorization: "Bearer " + token }),
    },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(10000),
  });
  assert.equal(response.status, status, path + " HTTP " + response.status);
  if (status === 200) return response.json();
}

async function login() {
  assert.equal((await api("/api/health")).ok, true);
  await api(group, { status: 401 });
  await api("/api/auth/login", { body: { username: "root", password: "root" }, status: 401 });
  const auth = await api("/api/auth/login", { body: { username: "root", password } });
  assert.equal(auth.isAdmin, true);
  assert.ok(auth.token);
  return auth.token;
}

async function mockRoundTrip(token) {
  const member = await api(group + "/members", {
    token, body: { groupId, kind: "agent", adapter: "mock", displayName: "CI Mock", roleDescription: "CI" },
  });
  assert.ok(member.id);
  const { runIds, message } = await api("/api/messages", {
    token, body: { groupId, senderMemberId: "seed-member-owner-root", content: "@CI Mock hello", mentionMemberIds: [member.id] },
  });
  assert.equal(runIds.length, 1);
  const deadline = performance.now() + 30000;
  while (performance.now() < deadline) {
    const { runs, messages } = await api(group, { token });
    const run = runs.find((r) => r.id === runIds[0]);
    assert.equal(run?.rootMessageId, message.id);
    assert.equal(run.agentMemberId, member.id);
    if (run.status === "completed") {
      const reply = messages.find((m) => m.id === run.outputMessageId);
      assert.equal(reply?.status, "completed");
      assert.equal(reply.senderMemberId, member.id);
      assert.match(reply.content, /本地模拟 Agent/);
      return reply.id;
    }
    assert.ok(["queued", "running"].includes(run.status), "Mock run ended in " + run.status);
    await delay(100);
  }
  throw Error("Mock run timed out");
}

try {
  await writeFile(passwordFile, password, { mode: 0o600 });
  origin = await start(true);
  const reply = await mockRoundTrip(await login());
  await stop();
  await rm(passwordFile);
  origin = await start(false);
  const saved = await api(group, { token: await login() });
  assert.ok(saved.messages.some((m) => m.id === reply && m.status === "completed"));

  browser = await chromium.launch({ headless: true });
  const page = await browser.newPage();
  const errors = [];
  const assets = new Set();
  page.on("pageerror", (e) => errors.push(e.name));
  page.on("response", (response) => {
    const type = response.request().resourceType();
    if (["script", "stylesheet"].includes(type)) {
      if (!response.ok()) errors.push(type);
      assets.add(type);
    }
  });
  const index = await page.goto(origin);
  assert.equal(index.status(), 200);
  const html = await index.text();
  assert.match(html, /id="root"/);
  const paths = [...html.matchAll(/(?:src|href)="(\/assets\/[^"]+\.(?:js|css))"/g)];
  assert.ok(paths.length > 0);
  for (const [, path] of paths) {
    const asset = await page.request.get(origin + path);
    assert.equal(asset.status(), 200);
    assert.match(asset.headers()["content-type"], path.endsWith(".js") ? /javascript/ : /text\/css/);
  }
  await page.locator('.auth-form input[autocomplete="username"]').fill("root");
  await page.locator('.auth-form input[type="password"]').fill(password);
  await page.locator('.auth-form button[type="submit"]').click();
  await page.locator(".pv-root #app #content").first().waitFor();
  await page.getByText(/本地模拟 Agent/).first().waitFor();
  assert.deepEqual(errors, []);
  assert.ok(assets.has("script") && assets.has("stylesheet"));
  console.log("Web smoke OK: auth, mock run, persisted reply, browser login and chat");
} finally {
  try {
    await browser?.close();
  } finally {
    await stop();
    await rm(tmp, { recursive: true, force: true });
  }
}
