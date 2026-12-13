// BR-280. A temporary project, two independent members, no external CLI.
import assert from "node:assert/strict";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyEffort() {
  await withWebServer(async ({ start, stop, dir, login, api }) => {
    const password = secret();
    const origin = await start({ password });
    const admin = { username: "root", password, ...(await login("root", password)) };
    const groupId = "effort";
    const base = "/api/groups/" + groupId;
    const first = groupId + "-agent";
    const member = id => base + "/members/" + id;
    const endpoint = id => member(id) + "/effort";
    const marker = "Member reasoning test";
    seedProjects(dir, [groupId, "other"]);
    const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      db.exec(`PRAGMA busy_timeout=5000;
        UPDATE members SET display_name='Writer' WHERE id='effort-agent';
        UPDATE agent_profiles SET adapter='codex' WHERE member_id='effort-agent';
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
          VALUES('peer','effort','agent','Researcher','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
          VALUES('peer','codex','ready',1);`);
      db.prepare("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('marker','effort','effort-owner',?,'completed',1)").run(marker);
    } finally {
      db.close();
    }
    const shared = (await api(base, { token: admin.token })).group;
    const guest = await accounts({ api, login, token: admin.token, shared })("reader");
    const get = id => api(endpoint(id), { token: admin.token });
    const put = (actor, id, expectedAdapter, effort, status = 200) => api(endpoint(id), {
      method: "PUT", token: actor.token, body: { expectedAdapter, effort }, status, label: "BR-280 effort",
    });
    await put(guest, first, "codex", "low", 403);
    await api(endpoint(first), { token: guest.token, status: 403 });
    await put(admin, first, "codex", "invalid", 400);
    await put(admin, "peer", "codex", "medium");
    assert.deepEqual(await get(first), { memberId: first, adapter: "codex", effort: null });
    const errors = [];
    const browser = await chromium.launch();
    try {
      const open = accountPages({ browser, origin, marker, errors, groupId });
      for (const legacy of [false, true]) {
        const page = await open(admin, legacy);
        await page.locator(legacy ? ".wp-m-row" : "button.memberRow").filter({ hasText: "Writer" }).first().click();
        const select = page.getByRole("combobox", { name: "推理强度", exact: true });
        const edit = button(page, "配置推理强度");
        const current = legacy ? "low" : "";
        await edit.click();
        assert.equal(await select.inputValue(), current);
        const section = page.locator("form").filter({ has: select });
        await select.selectOption("medium");
        await button(section, "取消").click();
        assert.equal((await get(first)).effort, current || null);
        await edit.click();
        const effort = legacy ? "high" : "low";
        await select.selectOption(effort);
        await button(page, "保存推理强度").click();
        await page.getByText("推理强度已保存。", { exact: true }).first().waitFor();
        assert.equal((await get(first)).effort, effort);
        assert.equal((await get("peer")).effort, "medium");
        await page.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await stop();
    await start();
    assert.equal((await get(first)).effort, "high");
    await api(member(first) + "/cli", {
      method: "PUT", token: admin.token, body: { expectedAdapter: "codex", adapter: "opencode" },
    });
    await put(admin, first, "codex", "high", 409);
    assert.equal((await get(first)).effort, null);
    await put(admin, first, "opencode", "high", 400);
    const model = (value, status = 200) => api(member(first) + "/cli-setting", {
      method: "PUT", token: admin.token, body: { expectedAdapter: "opencode", field: "model", value }, status,
    });
    await model("fixture/model");
    await put(admin, first, "opencode", "low");
    await model("fixture/model#high", 400);
    await put(admin, first, "opencode", null);
    assert.equal((await get(first)).effort, null);
    assert.equal((await get("peer")).effort, "medium");
    assert.equal((await api(base, { token: admin.token })).runs.length, 0);
    console.log("Effort OK: two layouts, isolated peers, cancellation, restart, adapter reset and explicit variants");
  });
}
