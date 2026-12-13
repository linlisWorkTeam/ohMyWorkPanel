// BR-280/283. Seed an isolated pair with the same adapter and no executable.
// A switch must not run either CLI, migrate its credentials or reset a peer.
import assert from "node:assert/strict";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyCliSwitch() {
  await withWebServer(async ({ start, stop, dir, login, api }) => {
    const password = secret();
    const origin = await start({ password });
    const admin = { username: "root", password, ...(await login("root", password)) };
    const groupId = "tools";
    const base = "/api/groups/" + groupId;
    const path = base + "/members/tools-agent/cli";
    const marker = "Tool settings test";
    seedProjects(dir, [groupId, "neighbor"]);
    const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      db.exec(`PRAGMA busy_timeout=5000;
        UPDATE members SET display_name='Planner',role_description='Architect' WHERE id='tools-agent';
        UPDATE agent_profiles SET adapter='codex',model='previous',cli_session_id='test-old',
          executable_path='old-cli',api_url='http://127.0.0.1:9/v1' WHERE member_id='tools-agent';
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
          VALUES('peer','tools','agent','Teammate','','',1);
        INSERT INTO agent_profiles(member_id,adapter,model,runtime_status,updated_at)
          VALUES('peer','codex','peer-model','ready',1);`);
      db.prepare("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('marker','tools','tools-owner',?,'completed',1)").run(marker);
    } finally {
      db.close();
    }
    const view = () => api(base, { token: admin.token });
    const shared = (await view()).group;
    const guest = await accounts({ api, login, token: admin.token, shared })("observer");
    const change = (actor, expectedAdapter, adapter, status) => api(path, {
      method: "PUT", token: actor.token, body: { expectedAdapter, adapter }, status, label: "BR-283 change",
    });
    await change(guest, "codex", "claude-code", 403);
    await change(admin, "codex", "connecter-remote", 400);
    await change(admin, "codex", "custom", 400);
    await change(admin, "codex", "codex", 200);
    const read = async () => {
      const state = await view();
      assert.equal(state.runs.length, 0);
      assert.equal(state.members.find(m => m.id === "peer").model, "peer-model");
      const current = state.members.find(m => m.id === "tools-agent");
      assert.equal(current.roleDescription, "Architect");
      return current;
    };
    assert.equal((await read()).model, "previous");
    const save = (actor, expectedAdapter, value, status, field = "model") => api(path + "-setting", {
      method: "PUT", token: actor.token, body: { expectedAdapter, field, value }, status, label: "CLI-specific setting",
    });
    await save(guest, "codex", "wrong", 403);
    await save(admin, "codex", "unavailable", 403, "apiKey");
    const errors = [];
    const browser = await chromium.launch();
    try {
      const open = accountPages({ browser, origin, marker, errors, groupId });
      for (const legacy of [false, true]) {
        const page = await open(admin, legacy);
        const from = legacy ? "claude-code" : "codex";
        const to = legacy ? "codex" : "claude-code";
        await page.locator(legacy ? ".wp-m-row" : "button.memberRow").filter({ hasText: "Planner" }).first().click();
        const select = page.getByRole("combobox", { name: "目标 CLI" });
        await select.selectOption(to);
        const apply = button(page, "切换 CLI");
        page.once("dialog", dialog => dialog.dismiss());
        await apply.click();
        assert.equal((await read()).adapter, from);
        await select.selectOption(to);
        page.once("dialog", dialog => dialog.accept());
        const [response] = await Promise.all([
          page.waitForResponse(r => r.url() === origin + path && r.request().method() === "PUT"),
          apply.click(),
        ]);
        assert.equal(response.status(), 200);
        const updated = await read();
        assert.equal(updated.adapter, to);
        assert.equal(updated.runtimeStatus, "unknown");
        assert.ok(!updated.model && !updated.apiUrl && !updated.apiKeySet && !updated.executablePath);
        await change(admin, from, to, 409);
        await save(admin, from, "late", 409);
        assert.ok(!(await read()).model);
        await save(admin, to, "chosen", 200);
        assert.equal((await read()).model, "chosen");
        await page.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await stop();
    await start();
    const current = await read();
    assert.equal(current.adapter, "codex");
    assert.equal(current.model, "chosen");
    console.log("CLI changes OK: permissions, stale writes, cancellation, two layouts, scoped reset and restart");
  });
}
