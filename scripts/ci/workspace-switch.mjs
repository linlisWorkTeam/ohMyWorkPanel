// B34. Use the real settings panels and a separate invited account. This
// fixture changes only disposable paths and never grants access to a CLI.
import assert from "node:assert/strict";
import { join, relative } from "node:path";
import { mkdir, readFile, readdir, writeFile } from "node:fs/promises";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyWorkspaceSwitch() {
  await withWebServer(async ({ start, stop, dir, login, api }) => {
    const password = secret();
    const origin = await start({ password });
    const owner = { username: "root", password, ...(await login("root", password)) };
    const groupId = "relocate";
    const base = "/api/groups/" + groupId;
    const target = join(dir, "new project");
    const old = join(dir, "former");
    const marker = "Keep this conversation";
    const memo = "The same project after switching";
    const dbPath = join(dir, "data", "ohmyworkpanel.sqlite3");
    await mkdir(target);
    await mkdir(old);
    await writeFile(join(old, "source.txt"), marker);
    await writeFile(join(target, "another.txt"), memo);
    seedProjects(dir, [groupId, "untouched"]);
    const db = new DatabaseSync(dbPath);
    try {
      db.exec("PRAGMA busy_timeout=5000");
      db.prepare("UPDATE groups SET workspace_path=?,announcement=? WHERE id IN ('relocate','untouched')")
        .run(old, memo);
      db.prepare("UPDATE agent_profiles SET workspace_path=? WHERE member_id='relocate-agent'")
        .run(join(old, "nested"));
      db.prepare("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('note','relocate','relocate-owner',?,'completed',1)").run(marker);
      db.prepare("INSERT INTO experiences(id,group_id,source_member_id,title,content,tags,created_at,updated_at) VALUES('persistent','relocate','relocate-agent','Memory',?,'',1,1)").run(memo);
      db.exec("INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at) VALUES('kept-version','relocate','Keep','feature','planning',1,1)");
    } finally {
      db.close();
    }
    const view = (path = base) => api(path, { token: owner.token });
    const shared = (await view()).group;
    const member = await accounts({ api, login, token: owner.token, shared })("move_guest");
    const move = (actor, workspacePath, status = 200) => api(base + "/workspace", {
      method: "PUT", token: actor.token, body: { workspacePath }, status, label: "BR-268 switch",
    });
    const verify = async expected => {
      const { group, members } = await view();
      assert.equal(group.workspacePath, expected);
      assert.equal(group.announcement, memo);
      const agent = members.find(m => m.id === "relocate-agent");
      assert.equal(relative(expected, agent.workspacePath.replace(/^\\\\\?\\/, "")), "nested");
      assert.equal((await view("/api/groups/untouched")).group.workspacePath, old);
    };
    await move(member, target, 403);
    await move(owner, join(dir, "absent"), 400);
    await move(owner, target);
    await verify(target);
    const errors = [];
    const browser = await chromium.launch();
    try {
      const open = accountPages({ browser, origin, errors, marker, groupId });
      for (const legacy of [false, true]) {
        const dest = legacy ? target : old;
        const page = await open(owner, legacy);
        if (legacy) await page.getByRole("tab", { name: "设置", exact: true }).click();
        else await page.getByTitle("群设置", { exact: true }).click();
        const box = page.getByRole("region", { name: "群工作目录" });
        await box.getByRole("textbox", { name: "工作目录绝对路径" }).fill(dest);
        await button(box, "打开").click();
        const [response] = await Promise.all([
          page.waitForResponse(r => r.url() === origin + base + "/workspace" && r.request().method() === "PUT"),
          button(box, "更新群工作区").click(),
        ]);
        assert.equal(response.status(), 200);
        await box.getByText("群工作目录已更新。", { exact: true }).waitFor();
        await verify(dest);
        await page.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await stop();
    await start({ password });
    owner.token = (await login("root", password)).token;
    await verify(target);
    const persisted = new DatabaseSync(dbPath, { readOnly: true });
    try {
      assert.equal(persisted.prepare("SELECT content FROM experiences WHERE id='persistent'").get().content, memo);
      assert.equal(persisted.prepare("SELECT content FROM messages WHERE id='note'").get().content, marker);
      assert.equal(persisted.prepare("SELECT group_id FROM project_versions WHERE id='kept-version'").get().group_id, groupId);
    } finally {
      persisted.close();
    }
    assert.deepEqual(await readdir(old), ["source.txt"]);
    assert.deepEqual(await readdir(target), ["another.txt"]);
    assert.equal(await readFile(join(old, "source.txt"), "utf8"), marker);
    assert.equal(await readFile(join(target, "another.txt"), "utf8"), memo);
    console.log("Workspace switch OK: authorization, both layouts, relative paths, history, isolation and restart");
  });
}
