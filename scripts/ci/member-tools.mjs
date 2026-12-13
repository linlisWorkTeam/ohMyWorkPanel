// BR-281. Panel permissions can narrow the established grants, never widen them.
import assert from "node:assert/strict";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyMemberTools() {
  await withWebServer(async ({start,stop,dir,login,api})=>{
    const password = secret();
    const origin = await start({ password });
    const admin = { username: "root", password, ...(await login("root", password)) };
    const groupId = "access";
    const base = "/api/groups/" + groupId;
    const first = groupId + "-agent";
    const endpoint = id => base + "/members/" + id + "/panel-tools";
    const marker = "Panel tools test";
    seedProjects(dir, [groupId, "neighbor"]);
    const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      db.exec(`PRAGMA busy_timeout=5000;
        UPDATE members SET display_name='Planner' WHERE id='access-agent';
        UPDATE agent_profiles SET adapter='codex' WHERE member_id='access-agent';
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
          VALUES('peer','access','agent','Teammate','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
          VALUES('peer','codex','ready',1);`);
      db.prepare("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('marker','access','access-owner',?,'completed',1)").run(marker);
    } finally {
      db.close();
    }
    const shared = (await api(base, { token: admin.token })).group;
    const guest = await accounts({ api, login, token: admin.token, shared })("reader");
    const get = id => api(endpoint(id), { token: admin.token });
    const put = (actor, id, body, status = 200) => api(endpoint(id), {
      method: "PUT", token: actor.token, body, status, label: "BR-281 panel tools",
    });
    const defaults = { contextLookup: true, gitActions: true, crossGroup: true };
    await put(guest, first, defaults, 403);
    await api(endpoint(first), { token: guest.token, status: 403 });
    await put(admin, "neighbor-agent", defaults, 403);
    await put(admin, first, {gitActions:false}, 400);
    await put(admin, first, {...defaults, privateOverride:true}, 400);
    assert.deepEqual(await get(first), defaults);
    const errors = [];
    const browser = await chromium.launch();
    const expected = {...defaults};
    try {
      const open = accountPages({ browser, origin, marker, errors, groupId });
      for (const legacy of [false, true]) {
        const page = await open(admin, legacy);
        await page.locator(legacy ? ".wp-m-row" : "button.memberRow").filter({ hasText: "Planner" }).first().click();
        const edit = button(page, "配置面板工具");
        const form = page.getByRole("form", {name:"面板工具权限"});
        await edit.click();
        await form.getByRole("checkbox", {name:"跨群协作"}).uncheck();
        await button(form, "取消").click();
        assert.deepEqual(await get(first),expected);
        await edit.click();
        const option = legacy ? "项目上下文检索" : "面板 Git 操作";
        const field = legacy ? "contextLookup" : "gitActions";
        await form.getByRole("checkbox", {name:option}).uncheck();
        if (legacy) {
          // Another window revokes collaboration while this editor is open.
          const revised = { ...expected, crossGroup: false };
          await put(admin, first, { ...revised, expected });
          const [conflict] = await Promise.all([
            page.waitForResponse(r => r.url() === origin + endpoint(first) && r.request().method() === "PUT"),
            button(form, "保存面板工具权限").click(),
          ]);
          assert.equal(conflict.status(), 409);
          await form.getByRole("alert").filter({ hasText: "已读取最新权限" }).waitFor();
          expected.crossGroup = false;
          assert.deepEqual(await get(first), expected);
          assert.equal(await form.getByRole("checkbox", { name: "跨群协作" }).isChecked(), false);
          assert.equal(await form.getByRole("checkbox", { name: option }).isChecked(), true);
          await form.getByRole("checkbox", { name: option }).uncheck();
        }
        const [response] = await Promise.all([
          page.waitForResponse(r => r.url() === origin + endpoint(first) && r.request().method() === "PUT"),
          button(form, "保存面板工具权限").click(),
        ]);
        assert.equal(response.status(), 200);
        assert.deepEqual(response.request().postDataJSON().expected, expected);
        await page.getByText("面板工具权限已保存。", {exact:true}).first().waitFor();
        const stale = { ...expected };
        expected[field]=false;
        await put(admin, first, { ...stale, crossGroup: false, expected: stale }, 409);
        assert.deepEqual(await get(first), expected);
        assert.deepEqual(await get("peer"), defaults);
        await page.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await stop();
    await start();
    assert.deepEqual(await get(first),expected);
    await api(base + "/members/" + first + "/cli", {
      method:"PUT",token:admin.token,body:{expectedAdapter:"codex",adapter:"claude-code"},
    });
    assert.deepEqual(await get(first),expected);
    assert.deepEqual(await get("peer"),defaults);
    assert.equal((await api(base,{token:admin.token})).runs.length,0);
    console.log("Panel tool restrictions OK: roles, both layouts, isolation, restart and adapter switch");
  });
}
