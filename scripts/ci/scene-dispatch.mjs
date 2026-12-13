import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifySceneDispatch() {
  await withWebServer(async ({ start, dir, api }) => {
    const admin = { username: "root", password: secret() };
    const origin = await start({ password: admin.password });
    const groupId = "scene-test";
    const marker = "Click an actor";
    seedProjects(dir, [groupId, "scene-next"]);
    const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      db.exec("PRAGMA busy_timeout=5000");
      db.prepare(`INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
        VALUES('before-dispatch',?,?,?,'completed',1)`).run(groupId, groupId + "-owner", marker);
      db.exec(`INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
        VALUES('first-version','scene-test','Stage','feature','planning',1,1)`);
    } finally {
      db.close();
    }
    const browser = await chromium.launch();
    const errors = [];
    try {
      const open = accountPages({ browser, origin, errors, marker, groupId });
      for (const legacy of [false, true]) {
        const page = await open(admin, legacy);
        const load = id => api("/api/groups/" + id, { token: admin.token });
        const original = await load(groupId);
        await page.locator(legacy ? ".group-nav" : "#tabs").getByRole("button", { name: /场景/ }).click();
        const actors = page.getByRole("group", { name: "成员执行状态" });
        await actors.getByRole("button", { name: /Offline/ }).click();
        const desk = page.getByRole("dialog", { name: "场景任务" });
        await button(desk, "查看成员资料").waitFor();
        const request = "Review current output " + (legacy ? "legacy" : "preview");
        await desk.getByLabel("任务内容").fill(request);
        const [response] = await Promise.all([
          page.waitForResponse(origin + "/api/messages"),
          button(desk, "发送给 Offline").click(),
        ]);
        assert.equal(response.status(), 200);
        await desk.waitFor({ state: "hidden" });
        const { message, runIds } = await response.json();
        assert.equal(message.content, request);
        assert.deepEqual([message.senderMemberId, runIds.length], [groupId + "-owner", 1]);
        const next = await load(groupId);
        assert.equal(next.runs.length, original.runs.length + 1);
        assert.equal(next.runs.find(run => run.id === runIds[0])?.agentMemberId, groupId + "-agent");
        await button(page, "新建场景任务").click();
        await button(desk, "查看历史与用量").click();
        const versionReport = await api("/api/metrics/runs?from=0&to=8640000000000000&by=version", { token: admin.token });
        assert.equal(versionReport.rows.find(row => row.id === "first-version")?.counts.runs, next.runs.length);
        const history = desk.getByRole("region", { name: "历史任务与用量" });
        await history.getByText("运行编号 " + runIds[0], { exact: true }).waitFor();
        assert.ok((await history.innerText()).includes("共 " + next.runs.length + " 次"));
        assert.ok(!(await history.innerText()).includes(request));
        await desk.getByLabel("任务内容").fill("Do not transfer this draft");
        await button(desk, "返回场景").click();
        await page.getByLabel("切换场景").selectOption("scene-next");
        await page.locator('select:has(option[value="scene-next"]:checked)').waitFor();
        await button(page, "新建场景任务").click();
        assert.equal(await desk.getByLabel("任务内容").inputValue(), "");
        assert.equal((await load("scene-next")).runs.length, 0);
        assert.equal(await history.getByRole("listitem").count(), 0);
        await button(desk, "查看历史与用量").click();
        await history.getByText(/共 0 次/).waitFor();
        await button(desk, "查看成员资料").click();
        await button(page, "编辑成员资料").click();
        await page.getByRole("form", { name: "执行成员资料" }).waitFor();
        await page.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    console.log("Scene dispatch OK: public request, one offline run, isolated room switch");
  });
}
