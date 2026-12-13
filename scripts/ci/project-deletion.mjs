// BR-261 and BR-264–267. Delete only isolated disposable projects. A second
// project shares the same name, workspace and accounts, never the same ID.
import { createDecipheriv } from "node:crypto";
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import { join } from "node:path";
import { writeFile, readFile } from "node:fs/promises";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyProjectDeletion() {
  await withWebServer(async ({ start, stop, login, api, dir }) => {
    const password = secret();
    const origin = await start({ password });
    const owner = { username: "root", password, ...(await login("root", password)) };
    const groupId = "dispose";
    const base = "/api/groups/" + groupId;
    const sibling = "/api/groups/keep";
    const project = path => api(path, { token: owner.token });
    seedProjects(dir, [groupId, "keep"]);
    const first = await project(base + "/deletion-preview");
    assert.equal(first.groupId, groupId);
    assert.ok(first.confirmation);
    const shared = (await project(base)).group;
    const guest = await accounts({ api, login, token: owner.token, shared })("deletion_guest");
    const erase = (body, status, actor = owner) => api(base, {
      status, method: "DELETE", token: actor.token, body, label: "BR-261 delete",
    });
    const body = ({ name, confirmation }) => ({ name, confirmation });
    await api(base + "/deletion-preview", { token: guest.token, status: 403 });
    await erase(body(first), 403, guest);
    await erase({ ...body(first), name: "wrong" }, 409);
    await erase(body(await project(sibling + "/deletion-preview")), 409);
    await api("/api/groups/seed-group-ohmyworkpanel/deletion-preview", { token: owner.token, status: 403 });
    const marker = "Disposable project history";
    const kept = "The other team's records";
    const path = join(dir, "data", "ohmyworkpanel.sqlite3");
    const sentinel = join(dir, "keep.txt");
    await writeFile(sentinel, kept);
    execFileSync("git", ["init", "--quiet", "--template=", dir], { cwd: dir });
    const head = join(dir, ".git", "HEAD");
    const original = await readFile(head, "utf8");
    const fixture = new DatabaseSync(path);
    try {
      fixture.exec(`PRAGMA busy_timeout=5000;
        UPDATE groups SET name='Twin' WHERE id IN ('dispose','keep');
        INSERT INTO experiences(id,group_id,source_member_id,title,content,tags,created_at,updated_at)
          VALUES('memo','dispose','dispose-agent','Knowledge','private lesson','',1,1);`);
      const message = fixture.prepare(`INSERT INTO messages(id, group_id, sender_member_id, content, status, created_at)
        VALUES(?,?,?,?, 'completed',1)`);
      message.run("disposable", "dispose", "dispose-owner", marker);
      message.run("kept", "keep", "keep-owner", kept);
    } finally {
      fixture.close();
    }
    const plan = await project(base + "/deletion-preview");
    assert.equal(plan.name, "Twin");
    await erase(body(first), 409);
    await erase(body(await project(sibling + "/deletion-preview")), 409);
    const browser = await chromium.launch();
    const errors = [];
    try {
      const open = accountPages({ browser, origin, errors, marker, groupId });
      const reader = await open(guest, true);
      await reader.getByRole("tab", { name: "设置", exact: true }).click();
      await reader.getByRole("region", { name: "群资料", exact: true }).waitFor();
      assert.equal(await button(reader, "永久删除项目群").count(), 0);
      const remove = async (legacy, confirm) => {
        const page = await open(owner, legacy);
        if (legacy) await page.getByRole("tab", { name: "设置", exact: true }).click();
        else await page.getByTitle("群设置", { exact: true }).click();
        await button(page, "永久删除项目群").click();
        const pane = page.getByRole("region", { name: "永久删除项目群", exact: true });
        await pane.getByText(groupId, { exact: true }).waitFor();
        await pane.getByText(dir, { exact: true }).waitFor();
        const input = pane.getByRole("textbox", { name: "输入群名称" });
        const submit = button(pane, "确认永久删除");
        await input.fill("twin");
        assert.ok(await submit.isDisabled());
        await input.fill("Twin");
        assert.ok(await submit.isEnabled());
        if (!confirm) {
          await button(pane, "取消").click();
          await button(page, "永久删除项目群").waitFor();
          assert.equal((await project(base)).group.id, groupId);
          await page.close();
          return;
        }
        const [reply] = await Promise.all([
          page.waitForResponse(r => r.url() === origin + base && r.request().method() === "DELETE"),
          submit.click(),
        ]);
        assert.equal(reply.status(), 200);
        assert.deepEqual(await reply.json(), { groupId });
        await page.locator('[data-group-id="keep"]').first().waitFor();
        await page.locator('[data-group-id="dispose"]').first().waitFor({ state: "detached" });
        await reader.getByText("暂未加入任何群", { exact: true }).waitFor();
        assert.equal(await reader.getByText(marker, { exact: true }).count(), 0);
      };
      await remove(false, false);
      await remove(true, true);
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await erase(body(plan), 403);
    await stop();
    await start();
    owner.token = (await login("root", password)).token;
    const next = await login(guest.username, guest.password);
    assert.ok(next.token);
    assert.equal((await api("/api/groups", { token: next.token })).length, 0);
    assert.ok((await project(sibling)).messages.some(m => m.content === kept));
    assert.equal(await readFile(sentinel, "utf8"), kept);
    assert.equal(await readFile(head, "utf8"), original);
    const check = new DatabaseSync(path, { readOnly: true });
    try {
      assert.equal(check.prepare("SELECT count(*) AS n FROM groups WHERE id='dispose'").get().n, 0);
      const data = check.prepare("SELECT value FROM app_settings WHERE key='retired.knowledge.7.dispose.memo'").get();
      assert.ok(data?.value.startsWith("v1:") && !data.value.includes("private lesson"));
      // Prove the record survives process exit using this disposable data
      // directory's key, without relying on the server's in-memory cache.
      const [, nonce, ciphertext] = data.value.split(":");
      const encrypted = Buffer.from(ciphertext, "base64");
      const localKey = await readFile(join(dir, "data", "ohmyworkpanel.key"));
      const decoder = createDecipheriv("aes-256-gcm", localKey, Buffer.from(nonce, "base64"));
      decoder.setAuthTag(encrypted.subarray(-16));
      const memo = JSON.parse(Buffer.concat([decoder.update(encrypted.subarray(0, -16)), decoder.final()]).toString());
      assert.equal(memo.groupId, groupId);
      assert.equal(memo.content, "private lesson");
      assert.equal(check.prepare("SELECT count(*) AS n FROM experiences WHERE id='memo'").get().n, 0);
    } finally {
      check.close();
    }
    console.log("Project deletion OK: authorization, two layouts, confirmation, revocation, recovery and shared workspace");
  });
}
