// BR-293. A temporary project, two independent members, no external CLI.
import assert from "node:assert/strict";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyModelChoice() {
  await withWebServer(async ({ start, stop, dir, login, api }) => {
    const password = secret();
    const origin = await start({ password });
    const admin = { username: "root", password, ...(await login("root", password)) };
    const groupId = "models";
    const base = "/api/groups/" + groupId;
    const first = groupId + "-agent";
    const member = id => base + "/members/" + id;
    const endpoint = id => member(id) + "/model-choice";
    const marker = "Member model selection test";
    seedProjects(dir, [groupId, "other"]);
    const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      db.exec(`PRAGMA busy_timeout=5000;
        UPDATE members SET display_name='Writer' WHERE id='models-agent';
        UPDATE agent_profiles SET adapter='codex' WHERE member_id='models-agent';
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
          VALUES('peer','models','agent','Researcher','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
          VALUES('peer','codex','ready',1);`);
      db.prepare("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('marker','models','models-owner',?,'completed',1)").run(marker);
    } finally {
      db.close();
    }
    const shared = (await api(base, { token: admin.token })).group;
    const guest = await accounts({ api, login, token: admin.token, shared })("reader");
    const get = async id => (await api(base, { token: admin.token })).members.find(m => m.id === id).model ?? null;
    const save = (actor, expectedModel, model, status = 200) => api(endpoint(first), {
      token: actor.token, method: "PUT", status, label: "BR-293 member model",
      body: { expectedAdapter: "codex", expectedModel, model },
    });
    await save(guest, null, "fixture", 403);
    await save(admin, null, "--flag", 400);
    const custom = "fixture/custom-name:1";
    const errors = [];
    const add = { groupId, kind: "agent", adapter: "codex", displayName: "Extra", roleDescription: "CI" };
    await api(base + "/members", { token: admin.token, body: { ...add, model: "--flag" }, status: 400 });
    await api("/api/members/" + first + "/model", {
      token: admin.token, method: "PUT", body: { model: "--flag" }, status: 400,
    });
    const browser = await chromium.launch();
    try {
      const open = accountPages({ browser, origin, marker, errors, groupId });
      for (const legacy of [false, true]) {
        const page = await open(admin, legacy);
        if (legacy) {
          // Creation is on the members tab, before opening the detail pane.
          await page.locator(".add-member-button").click();
          const create = page.locator(".add-member-form");
          await create.getByLabel("显示名称").fill(add.displayName);
          await create.getByLabel("适配器").selectOption("codex");
          const entry = create.getByLabel("模型名称", { exact: true });
          assert.equal(await entry.inputValue(), "");
          await entry.fill(custom);
          const [response] = await Promise.all([
            page.waitForResponse(r => r.url() === origin + base + "/members" && r.request().method() === "POST"),
            button(create, "添加").click(),
          ]);
          assert.equal(response.status(), 200);
          assert.equal(response.request().postDataJSON().model, custom);
          const members = (await api(base, { token: admin.token })).members;
          assert.equal(members.find(m => m.displayName === add.displayName).model, custom);
        }
        await page.locator(legacy ? ".wp-m-row" : "button.memberRow").filter({ hasText: "Writer" }).first().click();
        const edit = button(page, "配置模型");
        const form = page.getByRole("form", { name: "成员模型" });
        const field = form.getByLabel("模型名称", { exact: true });
        await edit.click();
        assert.equal(await field.inputValue(), legacy ? custom : "");
        await field.fill("cancelled");
        await button(form, "取消").click();
        assert.equal(await get(first), legacy ? custom : null);
        await edit.click();
        await field.fill(legacy ? "" : custom);
        await button(form, "保存模型").click();
        await page.getByText("模型已保存。", { exact: true }).first().waitFor();
        assert.equal(await get(first), legacy ? null : custom);
        assert.equal(await get("peer"), null);
        await page.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await save(admin, null, custom);
    await save(admin, null, "stale-model", 409);
    await stop();
    await start();
    assert.equal(await get(first), custom);
    assert.equal((await api(base, { token: admin.token })).runs.length, 0);
    console.log("Model choice OK: custom, clear, cancel, permissions, stale writes and restart");
  });
}
