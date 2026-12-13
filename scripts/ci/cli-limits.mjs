// BR-281. A temporary project, two independent members, no external CLI.
import assert from "node:assert/strict";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyCliLimits() {
  await withWebServer(async ({ start, stop, dir, login, api }) => {
    const password = secret();
    const origin = await start({ password });
    const admin = { username: "root", password, ...(await login("root", password)) };
    const groupId = "limits";
    const base = "/api/groups/" + groupId;
    const first = groupId + "-agent";
    const member = id => base + "/members/" + id;
    const endpoint = id => member(id) + "/cli-limits";
    const marker = "Native limits test";
    seedProjects(dir, [groupId, "other"]);
    const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      db.exec(`PRAGMA busy_timeout=5000;
        UPDATE members SET display_name='Writer' WHERE id='limits-agent';
        UPDATE agent_profiles SET adapter='codex' WHERE member_id='limits-agent';
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
          VALUES('peer','limits','agent','Researcher','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
          VALUES('peer','codex','ready',1);`);
      db.prepare("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('marker','limits','limits-owner',?,'completed',1)").run(marker);
    } finally {
      db.close();
    }
    const shared = (await api(base, { token: admin.token })).group;
    const guest = await accounts({ api, login, token: admin.token, shared })("reader");
    const get = id => api(endpoint(id), { token: admin.token });
    const put = (actor, expectedAdapter, expectedRestricted, restricted, status = 200) =>
      api(endpoint(first), {
        method: "PUT", token: actor.token, status, label: "BR-281 native limits",
        body: { expectedAdapter, expectedRestricted, restricted },
      });
    await put(guest, "codex", false, true, 403);
    await api(endpoint(first), { token: guest.token, status: 403 });
    await put(admin, "codex", true, false, 409);
    assert.deepEqual(await get(first), { memberId: first, adapter: "codex", restricted: false });
    const errors = [];
    const browser = await chromium.launch();
    try {
      const open = accountPages({ browser, origin, marker, errors, groupId });
      for (const legacy of [false, true]) {
        const page = await open(admin, legacy);
        await page.locator(legacy ? ".wp-m-row" : "button.memberRow").filter({ hasText: "Writer" }).first().click();
        const edit = button(page, "配置 CLI 限制");
        const form = page.getByRole("form", { name: "CLI 限制" });
        const toggle = form.getByRole("checkbox", { name: "启用原生限制" });
        await edit.click();
        assert.equal(await toggle.isChecked(), legacy);
        await toggle.setChecked(!legacy);
        await button(form, "取消").click();
        assert.equal((await get(first)).restricted, legacy);
        await edit.click();
        await toggle.setChecked(!legacy);
        const [response] = await Promise.all([
          page.waitForResponse(r => r.url() === origin + endpoint(first) && r.request().method() === "PUT"),
          button(form, "保存 CLI 限制").click(),
        ]);
        assert.equal(response.status(), 200);
        assert.deepEqual(response.request().postDataJSON(), {
          expectedAdapter: "codex", expectedRestricted: legacy, restricted: !legacy,
        });
        await page.getByText("CLI 限制已保存。", { exact: true }).first().waitFor();
        assert.equal((await get(first)).restricted, !legacy);
        assert.equal((await get("peer")).restricted, false);
        await page.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await put(admin, "codex", false, true);
    await stop();
    await start();
    assert.equal((await get(first)).restricted, true);
    const change = (expectedAdapter, adapter, status = 200) => api(member(first) + "/cli", {
      method: "PUT", token: admin.token, body: { expectedAdapter, adapter }, status,
    });
    await change("codex", "opencode", 409);
    assert.deepEqual(await get(first), { memberId: first, adapter: "codex", restricted: true });
    await change("codex", "claude-code");
    await put(admin, "codex", true, false, 409);
    assert.deepEqual(await get(first), { memberId: first, adapter: "claude-code", restricted: true });
    await put(admin, "claude-code", true, false);
    await change("claude-code", "opencode");
    await put(admin, "opencode", false, true, 400);
    assert.equal((await get("peer")).restricted, false);
    assert.equal((await api(base, { token: admin.token })).runs.length, 0);
    console.log("CLI restrictions OK: two layouts, permission, restart, isolation and adapter compatibility");
  });
}
