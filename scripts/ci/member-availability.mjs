// BR-294. No real CLI is involved, including when the old behavior is exercised.
import assert from "node:assert/strict";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyAvailability() {
  await withWebServer(async ({ start, stop, dir, login, api }) => {
    const password = secret();
    const origin = await start({ password });
    const root = await login("root", password);
    const groupId = "dispatch";
    const base = "/api/groups/" + groupId;
    seedProjects(dir, [groupId]);
    const shared = (await api(base, { token: root.token })).group;
    const user = await accounts({ api, login, token: root.token, shared })("requester");
    const offline = groupId + "-agent";
    const marker = "Preserved request history";
    const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      db.exec(`PRAGMA busy_timeout=5000;
        UPDATE agent_profiles SET runtime_status='unavailable' WHERE member_id='dispatch-agent';
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
          VALUES('peer','dispatch','agent','Available','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
          VALUES('peer','mock','ready',1);`);
      db.prepare("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('marker','dispatch','dispatch-owner',?,'completed',1)").run(marker);
    } finally {
      db.close();
    }
    const send = (content, mentionMemberIds, status = 400) => api("/api/messages", {
      token: user.token, body: { groupId, senderMemberId: user.id, content, mentionMemberIds },
      status, label: "BR-294 unavailable target",
    });
    const clean = async () => {
      const state = await api(base, { token: user.token });
      assert.equal(state.runs.length, 0);
      assert.ok(state.messages.every(m => !m.content.includes("blocked-probe")));
    };
    await send("@Offline blocked-probe direct", [offline]);
    await send("@Available @Offline blocked-probe atomic", ["peer", offline]);
    await send("blocked-probe implicit", []);
    await clean();
    const browser = await chromium.launch();
    const errors = [];
    try {
      const open = accountPages({ browser, origin, groupId, marker, errors });
      for (const legacy of [false, true]) {
        const page = await open(user, legacy);
        const input = page.locator(legacy ? ".wp-composer textarea" : ".composer textarea");
        const draft = "@Offline blocked-probe " + legacy;
        await input.fill(draft);
        await input.press("Enter");
        await page.getByText(/不可用/).filter({ hasText: /重新检测|无法派发|暂时无法/ }).first().waitFor();
        assert.equal(await input.inputValue(), draft);
        await clean();
        await page.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await stop();
    const restarted = await start();
    await clean();
    const path = "/api/members/" + offline + "/detect";
    await api(path, { method: "POST", token: user.token, status: 403 });
    const admin = { ...root, username: "root", password };
    const recovery = await chromium.launch();
    try {
      const open = accountPages({ browser: recovery, origin: restarted, groupId, marker, errors });
      for (const legacy of [false, true]) {
        const page = await open(admin, legacy);
        await page.locator(legacy ? ".wp-m-row" : "button.memberRow").filter({ hasText: "Offline" }).first().click();
        const [response] = await Promise.all([
          page.waitForResponse(restarted + path),
          button(page, legacy ? "检测" : "重新检测").first().click(),
        ]);
        assert.equal(response.status(), 200);
        assert.equal(await response.json(), "ready");
        await button(page, "检测").first().waitFor();
        await page.close();
      }
      // BR-036, BR-294: retire one target only after the browser has resolved both IDs.
      // Exercise the actual HTTP transaction without racing a roster refresh.
      for (const legacy of [false, true]) {
        const page = await open(user, legacy);
        const input = page.locator(legacy ? ".wp-composer textarea" : ".composer textarea");
        const draft = "@Available @Offline blocked-probe stale " + legacy;
        const roster = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
        try {
          roster.exec("PRAGMA busy_timeout=5000");
          const toggle = roster.prepare("UPDATE members SET is_active=? WHERE id=?");
          const endpoint = restarted + "/api/messages";
          await page.route(endpoint, route => {
            toggle.run(0, offline);
            return route.continue();
          }, { times: 1 });
          await input.fill(draft);
          const [response] = await Promise.all([page.waitForResponse(endpoint), input.press("Enter")]);
          assert.deepEqual(response.request().postDataJSON().mentionMemberIds, ["peer", offline]);
          assert.equal(response.status(), 400, "BR-036: never dispatch a subset after roster changes");
          await page.getByText(/提及的成员已不可用/).first().waitFor();
          assert.equal(await input.inputValue(), draft);
          await clean();
        } finally {
          roster.prepare("UPDATE members SET is_active=1 WHERE id=?").run(offline);
          roster.close();
          await page.close();
        }
      }
      assert.deepEqual(errors, []);
    } finally {
      await recovery.close();
    }
    await clean();
    const current = await api(base, { token: user.token });
    assert.equal(current.members.find(m => m.id === offline).runtimeStatus, "ready");
    // A previously installed runner may disappear without an explicit
    // recheck. Never execute a real tool, even on a machine with Codex.
    const profile = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      profile.exec("PRAGMA busy_timeout=5000");
      for (const status of ["ready", "unknown"]) {
        profile.prepare("UPDATE agent_profiles SET adapter='codex',runtime_status=?,executable_path=? WHERE member_id='peer'")
          .run(status, join(dir, "removed", "missing-binary"));
        await send("@Offline @Available blocked-probe missing", [offline, "peer"]);
        await clean();
      }
      profile.exec("UPDATE agent_profiles SET adapter='mock',runtime_status='ready',executable_path=NULL WHERE member_id='peer'");
    } finally {
      profile.close();
    }
    const sent = await send("@Offline manual request", [offline], 200);
    assert.equal(sent.runIds.length, 1);
    console.log("Availability OK: explicit, implicit, atomic order, retained drafts, restart, missing executable and manual recovery");
  });
}
