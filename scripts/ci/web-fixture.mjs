// One database per journey. Restarts preserve it, but never reuse a developer's profile.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";

export async function withWebServer(test) {
  const binary = resolve(process.argv[2]);
  const dist = resolve(process.argv[3]);
  const dir = await mkdtemp(join(tmpdir(), "panel-journey-"));
  const passwordFile = join(dir, "bootstrap");
  let child, closed, origin;

  async function start({ password, directPassword, adapterFixture = false, expectInvalidPassword = false, expectInvalidConfig = false } = {}) {
    assert.ok(!child, "Stop the current server before restarting");
    const env = {
      ...Object.fromEntries(Object.entries(process.env).filter(([key]) =>
        /^(PATH|PATHEXT|SYSTEMROOT|WINDIR|COMSPEC|LANG|LC_ALL|LD_LIBRARY_PATH)$/i.test(key))),
      HOME: dir, USERPROFILE: dir, APPDATA: dir, LOCALAPPDATA: dir, XDG_CONFIG_HOME: dir,
      TMPDIR: dir, TMP: dir, TEMP: dir,
      OHMYWORKPANEL_LOOPBACK_ONLY: "1",
      OHMYWORKPANEL_PORT: "0",
      OHMYWORKPANEL_CODEX_PROXY_PORT: "0",
      OHMYWORKPANEL_WEB_DIST: dist,
      OHMYWORKPANEL_DATA_DIR: join(dir, "data"),
    };
    if (adapterFixture) {
      env.OHMYWORKPANEL_ROOT = dir;
      env.OHMYWORKPANEL_ADAPTER_ROOTS = "adapters";
    }
    if (directPassword !== undefined) env.OHMYWORKPANEL_ADMIN_PASSWORD = directPassword;
    const invalid = expectInvalidPassword || expectInvalidConfig;
    if (password !== undefined) {
      await writeFile(passwordFile, password + "\r\n", { mode: 0o600 });
      env.OHMYWORKPANEL_ADMIN_PASSWORD_FILE = passwordFile;
    } else {
      await rm(passwordFile, { force: true });
    }
    // Request logs may include invitation tokens. Never forward stdout or stderr.
    child = spawn(binary, [], { cwd: dir, env, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
    closed = new Promise(resolve => child.once("close", resolve));
    const lines = createInterface({ input: child.stdout });
    let diagnostic = "";
    child.stderr.setEncoding("utf8").on("data", chunk => {
      if (invalid) diagnostic = (diagnostic + chunk).slice(0, 4096);
    });
    await once(child, "spawn");
    const timeout = setTimeout(() => child.kill(), 30000);
    try {
      for await (const line of lines) {
        const match = line.match(/^ohMyWorkPanel Web Server -> (http:\/\/127\.0\.0\.1:\d+)$/);
        if (match) {
          assert.ok(!invalid, "Invalid bootstrap configuration accepted");
          origin = match[1];
          return origin;
        }
      }
      const code = await closed;
      assert.ok(invalid && code && diagnostic.includes(expectInvalidPassword ? "管理员引导密码至少需要 16 字节" : "管理员"),
        "Unexpected exit before binding loopback, status " + code);
    } finally {
      clearTimeout(timeout);
      child.stdout.resume();
    }
  }

  async function stop() {
    if (!child) return;
    if (child.pid && child.exitCode === null && child.signalCode === null) child.kill();
    await closed;
    child = undefined;
    origin = undefined;
  }

  async function api(path, { token, body, status = 200, method = body === undefined ? "GET" : "POST", label } = {}) {
    assert.ok(origin, "Start the server before making requests");
    const response = await fetch(origin + path, {
      method,
      headers: {
        ...(body !== undefined && { "Content-Type": "application/json" }),
        ...(token && { Authorization: "Bearer " + token }),
      },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(10000),
      redirect: "error",
    });
    assert.equal(response.status, status, (label || method) + " HTTP " + response.status);
    if (response.ok && status !== 204) return response.json();
    await response.body?.cancel();
  }

  const login = (username, password) => api("/api/auth/login", { body: { username, password } });
  try {
    await test({ start, stop, api, login, dir });
  } finally {
    await stop();
    await rm(dir, { recursive: true, force: true, maxRetries: 3 });
  }
}
