// BR-289/290. This fixture never runs a remote agent or an installed CLI.
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright-core";
import { accountPages, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyAdapterScope() {
  await withWebServer(async ({ start, dir, login, api }) => {
    const directory = join(dir, "adapters");
    await mkdir(directory);
    for (const id of ["acme-cli", "codex"]) {
      await writeFile(join(directory, id + ".adapter.json"), JSON.stringify({
        id, displayName: "Fixture", executables: ["fixture"], args: ["run", "{prompt}"], stream: "jsonl",
      }));
    }
    const password = secret();
    const origin = await start({ password, adapterFixture: true });
    const { token } = await login("root", password);
    const groupId = "scope";
    seedProjects(dir, [groupId]);
    const path = "/api/groups/" + groupId + "/members";
    const body = { groupId, kind: "agent", displayName: "Blocked", roleDescription: "CI" };
    const remote = {
      ...body, adapter: "connecter-remote", connecterBaseUrl: "http://127.0.0.1:1",
      connecterBearer: secret(), connecterEnv: "fixture", connecterGroupRef: "wp:ci:scope",
      connecterTargetSubjectId: "test",
    };
    await api(path, { token, body: remote, status: 400, label: "BR-289 remote member" });
    const catalog = await api("/api/adapters", { token });
    assert.ok(catalog.every(row => row.source === "builtin"));
    assert.ok(catalog.some(row => row.id === "codex" && row.displayName !== "Fixture"));
    assert.ok(!catalog.some(row => ["acme-cli", "connecter-remote"].includes(row.id)));
    await api(path, { token, body: { ...body, adapter: "acme-cli" }, status: 400 });
    await api(path, { token, body: { ...body, adapter: "codex", executablePath: "alternate" }, status: 400 });
    await api(path, { token, body: { ...remote, adapter: "codex" }, status: 400 });
    const marker = "Adapter catalog test";
    const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      assert.equal(db.prepare("SELECT COUNT(*) AS n FROM members WHERE display_name='Blocked'").get().n, 0);
      assert.equal(db.prepare("SELECT COUNT(*) AS n FROM connecter_provider_profiles").get().n, 0);
      db.prepare("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('marker','scope','scope-owner',?,'completed',1)").run(marker);
    } finally {
      db.close();
    }
    await api(path, { token, body: { ...body, displayName: "Local", adapter: "codex" } });
    const errors = [];
    const browser = await chromium.launch();
    try {
      const open = accountPages({ browser, origin, marker, groupId, errors });
      const page = await open({ username: "root", password }, true);
      await page.locator(".add-member-button").click();
      const form = page.locator(".add-member-form");
      const options = form.getByLabel("适配器");
      await options.waitFor();
      const ids = await options.locator("option").evaluateAll(nodes => nodes.map(node => node.value));
      assert.ok(ids.includes("codex"));
      assert.ok(!ids.includes("connecter-remote") && !ids.includes("acme-cli"));
      assert.ok(ids.every(id => catalog.some(row => row.id === id)));
      assert.equal(await form.getByPlaceholder(/Connecter/).count(), 0);
      await options.selectOption("codex");
      assert.equal(await form.getByPlaceholder(/可执行文件/).count(), 0);
      await form.getByLabel("显示名称").fill("Local CLI");
      const [created] = await Promise.all([
        page.waitForResponse(r => r.url() === origin + path && r.request().method() === "POST"),
        form.getByRole("button", { name: "添加", exact: true }).click(),
      ]);
      assert.equal(created.status(), 200);
      const request = created.request().postDataJSON();
      assert.equal(request.adapter, "codex");
      assert.ok(!Object.keys(request).some(key => /connecter|executablePath/i.test(key)));
      await page.locator(".wp-m-row").filter({ hasText: "Local CLI" }).first().waitFor();
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    console.log("Adapter scope OK: local creation, remote rejection, no credentials or external overrides");
  });
}
