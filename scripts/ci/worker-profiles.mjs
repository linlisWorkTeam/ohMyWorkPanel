// BR-276–279. Requests go only to this test's local ChatBot. The private
// instructions must never be copied to a peer or a public group projection.
import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:http";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyWorkerProfiles() {
  await withWebServer(async ({ start, login, api, stop }) => {
    const password = secret();
    const origin = await start({ password });
    const admin = { username: "root", password, ...(await login("root", password)) };
    const { group } = await api("/api/groups", {
      token: admin.token, body: { name: "Workers", ownerName: "Owner", groupKind: "chat", workspacePath: "" },
    });
    const base = "/api/groups/" + group.id;
    const list = base + "/worker-profiles";
    const publicProfiles = token => api(list, { token, label: "BR-279 public avatars" });
    const initialList = await publicProfiles(admin.token).catch(error => {
      if (error instanceof SyntaxError) throw new Error("BR-279 worker profiles returned the static page instead of JSON");
      throw error;
    });
    assert.deepEqual(initialList, []);
    const provision = accounts({ api, login, token: admin.token, shared: group });
    const viewer = await provision("reader");
    const marker = "Member profiles test";
    const send = (content, mentionMemberIds) => api("/api/messages", {
      token: viewer.token, body: { groupId: group.id, senderMemberId: viewer.id, content, mentionMemberIds },
    });
    await send(marker, []);
    const captured = [];
    const models = [];
    const provider = createServer(async (req, res) => {
      let body = "";
      for await (const chunk of req) body += chunk;
      const request = JSON.parse(body);
      captured.push(request.messages);
      models.push(request.model);
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ choices: [{ message: { content: "local reply" } }], usage: { cost_usd: 0.00123 } }));
    });
    provider.listen(0, "127.0.0.1");
    await once(provider, "listening");
    let browser;
    try {
      const add = displayName => api(base + "/members", {
        token: admin.token, body: {
          groupId: group.id, displayName, kind: "chatbot", chatbotProvider: "custom", roleDescription: "Original role",
          apiUrl: "http://127.0.0.1:" + provider.address().port + "/v1", apiKey: secret(), model: "deepseek-v4.1-flash",
        },
      });
      const first = await add("WorkerOne");
      const second = await add("WorkerTwo");
      const profile = id => base + "/members/" + id + "/profile";
      const read = id => api(profile(id), { token: admin.token });
      const initial = await read(first.id);
      const other = await read(second.id);
      const prompt = "private-prompt-for-worker-one";
      await api(profile(first.id), { token: viewer.token, status: 403 });
      await api(profile(first.id), { token: viewer.token, method: "PUT", body: initial, status: 403 });
      await api(profile(first.id), {
        token: admin.token, method: "PUT", body: { ...initial, displayName: second.displayName }, status: 400,
      });
      const errors = [];
      browser = await chromium.launch();
      const open = accountPages({ browser, origin, marker, errors, groupId: group.id });
      const observer = await open(viewer, false);
      const renamed = "Designer";
      const row = (page, legacy, name) => page.locator(legacy ? ".wp-m-row" : "button.memberRow")
        .filter({ hasText: name }).first();
      for (const legacy of [false, true]) {
        const page = await open(admin, legacy);
        await row(page, legacy, legacy ? renamed : first.displayName).click();
        const edit = button(page, "编辑成员资料").first();
        await edit.click();
        const form = page.getByRole("form", { name: "执行成员资料" });
        const name = form.getByLabel("成员名称");
        const role = form.getByLabel("角色说明");
        const system = form.getByLabel("专属系统提示");
        if (!legacy) {
          await name.fill("Cancelled");
          await button(form, "取消").click();
          assert.deepEqual(await read(first.id), initial);
          await edit.click();
          await name.fill(renamed);
          await role.fill("Planner");
          await system.fill(prompt);
          const png = await page.evaluate(() => {
            const canvas = document.createElement("canvas");
            canvas.width = 96;
            canvas.height = 80;
            canvas.getContext("2d").fillRect(0, 0, 96, 80);
            return canvas.toDataURL("image/png");
          });
          await form.getByLabel("上传头像").setInputFiles({
            name: "sample.png", mimeType: "image/png", buffer: Buffer.from(png.split(",")[1], "base64"),
          });
          await button(form, "清除头像").waitFor();
        } else {
          assert.equal(await name.inputValue(), renamed);
          assert.equal(await role.inputValue(), "Planner");
          assert.equal(await system.inputValue(), prompt);
          await role.fill("Reviewer");
        }
        const [saved] = await Promise.all([
          page.waitForResponse(r => r.url() === origin + profile(first.id) && r.request().method() === "PUT"),
          button(form, "保存成员资料").click(),
        ]);
        assert.equal(saved.status(), 200);
        await page.getByText("成员资料已保存。", { exact: true }).first().waitFor();
        await row(observer, false, renamed).locator("img.member-avatar").waitFor();
        await page.close();
      }
      const updated = await read(first.id);
      assert.ok(updated.avatar?.startsWith("data:image/png;base64,"));
      assert.deepEqual(updated, { displayName: renamed, roleDescription: "Reviewer", systemPrompt: prompt, avatar: updated.avatar });
      assert.deepEqual(await read(second.id), other);
      const shown = await publicProfiles(viewer.token);
      assert.deepEqual(shown.find(m => m.memberId === first.id), { memberId: first.id, avatar: updated.avatar });
      assert.equal(shown.find(m => m.memberId === second.id)?.avatar, null);
      assert.ok(!JSON.stringify(await api(base, { token: viewer.token })).includes(prompt));
      await row(observer, false, renamed).click();
      await observer.locator(".worker-role").filter({ hasText: "Reviewer" }).first().waitFor();
      assert.equal(await button(observer, "编辑成员资料").count(), 0);
      assert.deepEqual(errors, []);
      await browser.close();
      browser = undefined;
      await stop();
      await start();
      assert.deepEqual(await read(first.id), updated);
      assert.deepEqual(await read(second.id), other);
      for (const [id, displayName] of [[first.id, renamed], [second.id, second.displayName]]) {
        const { runIds } = await send("@" + displayName + " inspect", [id]);
        assert.equal(runIds.length, 1);
        const deadline = performance.now() + 20000;
        for (;;) {
          const runs = await api(base + "/runs", { token: viewer.token });
          const status = runs.find(r => r.id === runIds[0])?.status;
          if (status === "completed") break;
          assert.ok(["queued", "running"].includes(status) && performance.now() < deadline, "Waiting for local ChatBot");
          await delay(50);
        }
      }
      assert.equal(captured.length, 2);
      assert.deepEqual(models, ["deepseek-v4.1-flash", "deepseek-v4.1-flash"]);
      const metrics = by => api("/api/metrics/runs?from=0&to=8640000000000000&by=" + by, { token: admin.token });
      const byModel = await metrics("model");
      assert.equal(byModel.rows.find(row => row.id === models[0])?.counts.runs, 2);
      assert.equal((await metrics("user")).rows.find(row => row.name === viewer.username)?.counts.runs, 2);
      assert.ok(!JSON.stringify(byModel).includes(prompt));
      assert.equal(byModel.totals.knownUsdMicros, 2460);
      assert.equal(byModel.rows.find(row => row.id === models[0])?.counts.incompleteCosts, 0);
      assert.ok(captured[0].some(m => m.role === "system" && m.content.includes(prompt) && m.content.includes("Reviewer")));
      assert.ok(!JSON.stringify(captured[0].filter(m => m.role !== "system")).includes(prompt));
      assert.ok(!JSON.stringify(captured[1]).includes(prompt));
      assert.ok(!JSON.stringify(await api(base, { token: viewer.token })).includes(prompt));
      const cleared = { ...updated, avatar: null, systemPrompt: "" };
      await api(profile(first.id), { token: admin.token, method: "PUT", body: cleared });
      assert.deepEqual(await read(first.id), cleared);
      assert.equal((await publicProfiles(viewer.token)).find(m => m.memberId === first.id)?.avatar, null);
      await stop();
      await start();
      assert.deepEqual(await metrics("model"), byModel, "Model usage and cost must survive a server restart");
      console.log("Worker profiles OK: two layouts, group visibility, permission, restart and separate system instructions");
    } finally {
      await browser?.close();
      provider.close();
      provider.closeAllConnections();
    }
  });
}
