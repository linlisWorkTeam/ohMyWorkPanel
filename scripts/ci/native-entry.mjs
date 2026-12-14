// BR-001..004, 012, 013 and 391. Run from the repository root on a private display.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as delay } from "node:timers/promises";

function build(dir, identifier) {
  const dist = join(dir, "desktop");
  const config = join(dir, "tauri.json");
  const target = join(dir, "target");
  const env = { ...process.env, CARGO_TARGET_DIR: target, CARGO_PROFILE_DEV_DEBUG: "0", CARGO_BUILD_JOBS: "2" };
  const run = (...args) => execFileSync(process.execPath, args, { stdio: "inherit", env });
  run("node_modules/vite/bin/vite.js", "build", "--outDir", dist);
  const index = join(dist, "index.html");
  const html = readFileSync(index, "utf8");
  assert.ok(html.includes("</body>"));
  const probe = readFileSync("scripts/ci/native-probe.js", "utf8");
  writeFileSync(join(dist, "native-probe.js"), probe.replace("CI_IDENTIFIER", identifier));
  writeFileSync(index, html.replace("</body>", '<script src="/native-probe.js"></script></body>'));
  writeFileSync(config, JSON.stringify({
    identifier,
    build: { beforeBuildCommand: null, frontendDist: relative("src-tauri", dist) },
  }));
  run("node_modules/@tauri-apps/cli/tauri.js", "build", "--debug", "--no-bundle", "--config", config, "--", "--locked");
  const exe = join(target, "debug", "ohmyworkpanel");
  assert.ok(existsSync(exe), "missing native test executable");
  return exe;
}

function snapshot(file) {
  if (!existsSync(file)) return null;
  const db = new DatabaseSync(file, { readOnly: true });
  try {
    const tables = db.prepare("SELECT count(*) AS n FROM sqlite_master WHERE type='table' AND name IN ('app_settings', 'users')").get();
    if (tables.n !== 2) return null;
    if (!db.prepare("SELECT 1 FROM pragma_table_info('users') WHERE name='is_admin'").get()) return null;
    return db.prepare(`
      SELECT (SELECT value FROM app_settings WHERE key='desktop_setup_step') AS step,
             (SELECT value FROM app_settings WHERE key='desktop_guide_access') AS access,
             (SELECT count(*) FROM users WHERE is_admin=1) AS admins,
             (SELECT username FROM users WHERE id='seed-user-root' AND is_admin=1) AS username,
             (SELECT password_hash FROM users WHERE id='seed-user-root') AS identity
    `).get();
  } catch (error) {
    if (error.errcode === 5 || error.errcode === 6) return null;
    throw error;
  } finally {
    db.close();
  }
}

// The first connection can observe db.rs before the role migration commits.
function verifySnapshot(dir) {
  const file = join(dir, "migration.sqlite3");
  const db = new DatabaseSync(file);
  try {
    db.exec(`
      CREATE TABLE app_settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
      CREATE TABLE users(id TEXT PRIMARY KEY, username TEXT NOT NULL UNIQUE,
        password_hash TEXT NOT NULL, created_at INTEGER NOT NULL);
      INSERT INTO users VALUES('seed-user-root', 'root', 'fixture', 0);
    `);
    assert.equal(snapshot(file), null, "wait for the role migration");
    db.exec(`
      ALTER TABLE users ADD COLUMN is_admin INTEGER NOT NULL DEFAULT 0;
      UPDATE users SET is_admin=1 WHERE id='seed-user-root';
      INSERT INTO app_settings VALUES('desktop_setup_step', 'admin');
    `);
    const row = snapshot(file);
    assert.equal(row.step, "admin");
    assert.equal(row.admins, 1);
    assert.equal(row.username, "root");
    db.exec("DROP TABLE app_settings; CREATE TABLE app_settings(key TEXT PRIMARY KEY)");
    assert.throws(() => snapshot(file), /no such column: value/);
  } finally {
    db.close();
  }
}

async function exercise(dir, identifier, exe, packaged = false) {
  const data = join(dir, "data");
  const file = join(data, identifier, "ohmyworkpanel.sqlite3");
  assert.ok(!existsSync(file), "refuse to reuse a profile");
  const env = {
    HOME: dir, XDG_RUNTIME_DIR: dir, XDG_DATA_HOME: data, XDG_CONFIG_HOME: join(dir, "config"), XDG_CACHE_HOME: join(dir, "cache"),
    PATH: process.env.PATH, DISPLAY: process.env.DISPLAY, XAUTHORITY: process.env.XAUTHORITY,
    DBUS_SESSION_BUS_ADDRESS: process.env.DBUS_SESSION_BUS_ADDRESS, LANG: "C.UTF-8",
    GDK_BACKEND: "x11", WEBKIT_DISABLE_DMABUF_RENDERER: "1", LIBGL_ALWAYS_SOFTWARE: "1",
  };
  const launch = () => {
    const child = spawn(exe, [], { env, cwd: dir, stdio: ["ignore", "ignore", "inherit"] });
    const closed = once(child, "exit");
    return { child, closed };
  };

  let identity;
  const steps = packaged ? ["admin"] : ["environment", "ready", "environment"];
  for (const [index, expected] of steps.entries()) {
    const { child, closed } = launch();
    try {
      const deadline = Date.now() + 45000;
      let row;
      do {
        await delay(100);
        assert.equal(child.exitCode ?? child.signalCode, null, "primary exited early");
        row = snapshot(file);
      } while (row?.step !== expected && Date.now() < deadline);
      assert.equal(row?.step, expected, "unexpected state after launch " + (index + 1));
      if (packaged) {
        // An instrumented build would fill in the form automatically.
        await delay(2500);
        assert.equal(child.exitCode ?? child.signalCode, null, "unpacked desktop exited early");
        assert.equal(snapshot(file)?.step, "admin", "desktop must wait for the user");
        console.log("Unpacked Linux desktop started with fresh administrator setup");
        continue;
      }
      assert.equal(row.username, "native_ci");
      assert.equal(row.admins, 1);
      if (index === 0) {
        assert.equal(row.access, null);
        assert.ok(row.identity);
        identity = row.identity;
      } else {
        assert.ok(row.identity === identity, "administrator changed across restart");
        assert.equal(row.access, "empty");
      }
      if (index === 1) {
        const second = launch();
        const timeout = setTimeout(() => second.child.kill("SIGKILL"), 10000);
        try {
          assert.deepEqual(await second.closed, [0, null], "second instance must exit normally");
          assert.equal(child.exitCode ?? child.signalCode, null);
          assert.equal(snapshot(file)?.step, "ready");
        } finally {
          clearTimeout(timeout);
        }
      }
      console.log("Native desktop launch", index + 1, expected);
    } finally {
      if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
      await closed;
    }
  }
}

assert.equal(process.platform, "linux");
assert.ok(process.env.DISPLAY && process.env.DBUS_SESSION_BUS_ADDRESS, "run inside xvfb-run and dbus-run-session");
const dir = mkdtempSync(join(tmpdir(), "panel-native-"));
try {
  verifySnapshot(dir);
  if (process.argv[2] === "--unpacked") {
    const { identifier } = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
    await exercise(dir, identifier, join(process.cwd(), "payload", "ohmyworkpanel"), true);
  } else if (process.argv[2] === "--package") {
    const { packageDesktop } = await import("./linux-desktop.mjs");
    const { identifier } = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
    const exe = packageDesktop(dir, join(process.env.CARGO_TARGET_DIR, "release", "ohmyworkpanel"));
    await exercise(dir, identifier, exe, true);
  } else {
    assert.equal(process.argv.length, 2);
    const identifier = "com.ohmyworkpanel.ci" + randomBytes(12).toString("hex");
    await exercise(dir, identifier, build(dir, identifier));
    console.log("Native desktop OK: admin, detection, skip, single instance, resume");
  }
} finally {
  rmSync(dir, { recursive: true, force: true, maxRetries: 3 });
}
