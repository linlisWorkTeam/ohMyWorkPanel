// Exercise the shared scene through the real packaged group routes and both browser layouts.
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifySharedScene() {
  await withWebServer(async ({ start, stop, dir, login, api }) => {
    const password = secret();
    const origin = await start({ password });
    const root = await login("root", password);
    const groupId = "shared-room";
    const base = "/api/groups/" + groupId;
    const marker = "Shared scene fixture";
    seedProjects(dir, [groupId, "other-room"]);
    const shared = (await api(base, { token: root.token })).group;
    const provision = accounts({ api, login, token: root.token, shared });
    const owner = await provision("sceneOwner");
    const visitor = await provision("sceneVisitor");
    const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      db.exec("PRAGMA busy_timeout=5000");
      db.prepare("UPDATE groups SET owner_member_id=? WHERE id=?").run(owner.id, groupId);
      db.prepare(`INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
        VALUES('room-history',?,?,?,'completed',1)`).run(groupId, owner.id, marker);
    } finally {
      db.close();
    }
    const put = (person, body, status) => api(base + "/scene", { token: person.token, method: "PUT", body, status });
    const body = { revision: "", theme: "sunset", layout: "rows", actors: [] };
    await put(root, body, 403);
    await put(visitor, body, 403);
    await put(owner, { ...body, actors: [{ memberId: "other-room-agent", tone: "mint", accessory: "crown" }] }, 400);
    const browser = await chromium.launch();
    const errors = [];
    let saved;
    try {
      const open = accountPages({ browser, origin, errors, marker, groupId });
      for (const legacy of [false, true]) {
        const page = await open(owner, legacy);
        await page.locator(legacy ? ".group-nav" : "#tabs").getByRole("button", { name: /场景/ }).click();
        await button(page, "布置场景").click();
        const editor = page.getByRole("dialog", { name: "布置场景" });
        const theme = legacy ? "sunset" : "ocean";
        if (legacy) assert.equal(await editor.getByLabel("房间主题").inputValue(), "ocean");
        await editor.getByLabel("房间主题").selectOption(theme);
        await editor.getByLabel("场景布局").selectOption("rows");
        await editor.getByLabel("角色配色").selectOption("mint");
        await editor.getByLabel("头饰").selectOption("crown");
        await button(editor, "保存场景").click();
        await editor.waitFor({ state: "hidden" });
        await page.locator('[data-layout="rows"][data-theme-name="' + theme + '"] canvas').waitFor();
        const next = (await api(base, { token: visitor.token })).scene;
        assert.ok(next.revision && next.revision !== saved?.revision);
        assert.equal(next.theme, theme);
        assert.deepEqual(next.actors, [{ memberId: groupId + "-agent", tone: "mint", accessory: "crown" }]);
        await put(owner, saved ?? body, 409);
        saved = next;
        await page.close();
        const guest = await open(visitor, legacy);
        await guest.locator(legacy ? ".group-nav" : "#tabs").getByRole("button", { name: /场景/ }).click();
        await guest.locator('[data-layout="rows"][data-theme-name="' + theme + '"] canvas').waitFor();
        assert.equal(await button(guest, "布置场景").count(), 0);
        await guest.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await stop();
    await start({ password });
    const { token } = await login(visitor.username, visitor.password);
    const snapshot = await api(base, { token });
    assert.deepEqual(snapshot.scene, saved);
    assert.equal(snapshot.runs.length, 0);
    console.log("Shared scene OK: creator, visitor, stale revision, both layouts, restart");
  });
}
