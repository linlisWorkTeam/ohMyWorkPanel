// BR-309. Older clients must not be able to create or export campaigns.
// Test with valid authentication and an actual historical group in both layouts.
import assert from "node:assert/strict";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright-core";
import { accountPages, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyRetiredMarketing() {
  await withWebServer(async ({ start, stop, login, api, dir }) => {
    const password = secret();
    const origin = await start({ password });
    const owner = { username: "root", password, ...(await login("root", password)) };
    const groupId = "retired";
    const member = groupId + "-owner";
    const marker = "The /market/docs path remains ordinary text";
    const base = "/api/groups/" + groupId;
    const collection = base + "/marketing/campaigns";
    const item = "/api/marketing/campaigns/historical";
    const actorMemberId = member;
    const file = join(dir, "data", "ohmyworkpanel.sqlite3");
    seedProjects(dir, [groupId]);
    await api(collection, { token: owner.token, status: 410, label: "BR-309 retired listing" });
    const db = new DatabaseSync(file);
    try {
      db.exec(`PRAGMA busy_timeout=5000;
        INSERT INTO content_campaigns(id,group_id,requested_by,planner_agent_id,writer_agent_id,status,
          source_mode,head_ref,snapshot_json,created_at,updated_at)
          VALUES('historical','retired','retired-owner','retired-agent','retired-agent',
            'approved','committed','local','{}',1,1);`);
      const add = db.prepare(`INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
        VALUES(?,'retired',?,?,'completed',?)`);
      add.run("old", member, "[[MARKETING_CAMPAIGN:historical]]", 1);
      add.run("internal", "retired-agent", "[[MARKETING_INTERNAL:historical:planning]]", 2);
      add.run("normal", member, marker, 3);
    } finally {
      db.close();
    }
    for (const [path, body] of [
      [collection, { groupId, requestedBy: member }],
      [item, undefined],
      [item + "/revise", { actorMemberId, feedback: "no new work" }],
      [item + "/approve", { actorMemberId }],
      [item + "/export", undefined],
    ]) await api(path, { token: owner.token, body, status: 410, label: "BR-309 " + path });
    await api("/api/messages", { token: owner.token, status: 400, body: {
      groupId, senderMemberId: member, content: "/market", mentionMemberIds: ["retired-agent"],
    } });
    const browser = await chromium.launch();
    const errors = [];
    try {
      const unexpected = [];
      const open = accountPages({ browser, origin, errors, marker, groupId, onRequest(request) {
        const path = new URL(request.url()).pathname;
        if (path.includes("/marketing/") || (path === "/api/messages" && request.method() === "POST")) {
          unexpected.push(path);
        }
      } });
      for (const legacy of [false, true]) {
        const page = await open(owner, legacy);
        assert.equal(await page.getByRole("button", { name: "内容", exact: true }).count(), 0);
        const composer = page.locator(legacy ? ".wp-composer textarea" : ".composer textarea");
        await composer.fill("/market");
        await composer.press("Enter");
        await page.getByText("该命令已停用。", { exact: false }).first().waitFor();
        await page.close();
      }
      assert.deepEqual(errors, []);
      assert.deepEqual(unexpected, [], "Retired cards or commands made a request");
    } finally {
      await browser.close();
    }
    await stop();
    const history = new DatabaseSync(file, { readOnly: true });
    try {
      assert.equal(history.prepare("SELECT count(*) AS n FROM content_campaigns").get().n, 1);
      assert.equal(history.prepare("SELECT status FROM content_campaigns WHERE id='historical'").get().status, "approved");
      assert.equal(history.prepare("SELECT count(*) AS n FROM messages WHERE group_id='retired'").get().n, 3);
      assert.equal(history.prepare("SELECT count(*) AS n FROM task_runs WHERE group_id='retired'").get().n, 0);
    } finally {
      history.close();
    }
    console.log("Retired marketing OK: endpoints, both layouts, commands and historical data");
  });
}
