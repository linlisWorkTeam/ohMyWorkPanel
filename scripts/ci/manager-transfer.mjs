// BR-272..274. Only change roles in an isolated project. No model request.
import assert from "node:assert/strict";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyManagerTransfer() {
  await withWebServer(async ({ start, stop, dir, login, api }) => {
    const password = secret();
    const origin = await start({ password });
    const owner = { username: "root", password, ...(await login("root", password)) };
    const groupId = "office";
    const base = "/api/groups/" + groupId;
    const marker = "Administrator handoff test";
    seedProjects(dir, [groupId, "neighbor"]);
    const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      db.exec(`PRAGMA busy_timeout=5000;
        UPDATE members SET display_name='FirstLead' WHERE id='office-agent';
        UPDATE agent_profiles SET adapter='codex' WHERE member_id='office-agent';
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
          VALUES('deputy','office','agent','NextLead','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
          VALUES('deputy','claude-code','ready',1);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
          VALUES('legacy-lead','office','agent','LegacyLead','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
          VALUES('legacy-lead','codex','ready',1);
        INSERT INTO connecter_provider_profiles(member_id,base_url,bearer_token,group_ref,target_subject_id,env,created_at,updated_at)
          VALUES('legacy-lead','offline','unused','office','legacy','env',1,1);`);
      db.prepare("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('point','office','office-owner',?,'completed',1)").run(marker);
    } finally {
      db.close();
    }
    const view = (actor = owner) => api(base, { token: actor.token });
    const shared = (await view()).group;
    const guest = await accounts({ api, login, token: owner.token, shared })("witness");
    const change = (actor, memberId, status = 200) => api(base + "/admin", {
      method: "PUT", token: actor.token, body: { memberId }, status, label: "BR-272 manager",
    });
    await change(guest, "deputy", 403);
    await change(owner, "neighbor-agent", 404);
    await change(owner, null, 400);
    await change(owner, "legacy-lead", 400);
    const unchanged = await view(guest);
    assert.equal(unchanged.group.adminMemberId, shared.adminMemberId);
    assert.equal(unchanged.handoffs?.length ?? 0, 0);
    assert.equal(unchanged.members.find(m => m.id === "legacy-lead")?.adapter, "connecter-remote");
    await change(owner, "deputy");
    const verify = async (id, count) => {
      const state = await view(guest);
      assert.equal(state.group.adminMemberId, id);
      assert.equal(state.handoffs?.length ?? 0, count, "One persisted A2A card per change");
      const card = state.handoffs.at(-1);
      assert.equal(card.targetMemberId, id);
      assert.equal(card.status, "delivered");
      assert.equal(card.fields.objective, "项目管理员交接");
      assert.equal(state.runs.length, 0);
    };
    await verify("deputy", 1);
    await change(owner, "deputy");
    await verify("deputy", 1);
    const errors = [];
    const browser = await chromium.launch();
    try {
      const open = accountPages({ browser, origin, errors, marker, groupId });
      for (const legacy of [false, true]) {
        const page = await open(owner, legacy);
        const member = legacy ? "NextLead" : "FirstLead";
        const target = legacy ? "deputy" : "office-agent";
        const previous = legacy ? "office-agent" : "deputy";
        const prior = legacy ? 2 : 1;
        const cards = page.getByRole("group", { name: "项目管理员交接", exact: true });
        await cards.nth(prior - 1).waitFor();
        await page.locator(legacy ? ".wp-m-row" : "button.memberRow").filter({ hasText: member }).first().click();
        const action = button(page, "设为项目管理员").first();
        page.once("dialog", dialog => dialog.dismiss());
        await action.click();
        await verify(previous, prior);
        page.once("dialog", dialog => dialog.accept());
        const [response] = await Promise.all([
          page.waitForResponse(r => r.url() === origin + base + "/admin" && r.request().method() === "PUT"),
          action.click(),
        ]);
        assert.equal(response.status(), 200);
        await page.keyboard.press("Escape");
        await cards.nth(prior).waitFor();
        const content = await cards.nth(prior).innerText();
        for (const label of ["进度","待办","版本","目标","已确认决策","记忆维护","FirstLead","NextLead"]) {
          assert.ok(content.includes(label), label);
        }
        await verify(target, prior + 1);
        await page.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await stop();
    await start({ password });
    guest.token = (await login(guest.username, guest.password)).token;
    await verify("deputy", 3);
    console.log("Manager transfer OK: roles, idempotence, two layouts, cancellation, visible history and restart");
  });
}
