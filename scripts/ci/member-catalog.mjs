// BR-291/292. Only this ephemeral catalog receives a synthetic credential.
import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:http";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyMemberCatalog() {
  await withWebServer(async ({ start, login, api }) => {
    const password = secret();
    const origin = await start({ password });
    const admin = { username: "root", password, ...(await login("root", password)) };
    const { group } = await api("/api/groups", {
      token: admin.token, body: { name: "Provider", ownerName: "Owner", groupKind: "chat", workspacePath: "" },
    });
    const groupId = group.id;
    const base = "/api/groups/" + groupId;
    const viewer = await accounts({ api, login, token: admin.token, shared: group })("reader");
    const marker = "Member model catalog";
    await api("/api/messages", {
      token: viewer.token, body: { groupId, senderMemberId: viewer.id, content: marker, mentionMemberIds: [] },
    });
    const key = secret();
    const calls = [];
    const item = "catalog/fixture-version:1";
    let fail = false;
    const stub = createServer((req, res) => {
      calls.push([req.method, req.url, req.headers.authorization === "Bearer " + key]);
      res.writeHead(fail ? 503 : 200, { "Content-Type": "application/json" });
      res.end(JSON.stringify(fail ? { error: key } : { data: [{ id: item }, { id: item }, { id: "--invalid" }] }));
    });
    stub.listen(0, "127.0.0.1");
    await once(stub, "listening");
    let browser;
    try {
      const worker = await api(base + "/members", {
        token: admin.token, body: {
          groupId, displayName: "CatalogBot", kind: "chatbot", chatbotProvider: "custom", roleDescription: "CI",
          apiUrl: "http://127.0.0.1:" + stub.address().port + "/v1", apiKey: key, model: "deepseek-v4.1-flash",
        },
      });
      const endpoint = base + "/members/" + worker.id + "/model-catalog";
      const body = { expectedAdapter: worker.adapter };
      await api(endpoint, { token: viewer.token, body, status: 403, label: "BR-291 catalog permissions" });
      await api(endpoint, { token: admin.token, body: { ...body, expectedAdapter: "codex" }, status: 409 });
      await api(endpoint, { token: admin.token, body: { ...body, url: "other" }, status: 400 });
      assert.deepEqual(calls, []);
      const errors = [];
      browser = await chromium.launch();
      const open = accountPages({ browser, origin, marker, groupId, errors });
      for (const legacy of [false, true]) {
        const page = await open(admin, legacy);
        await page.locator(legacy ? ".wp-m-row" : "button.memberRow").filter({ hasText: "CatalogBot" }).first().click();
        await button(page, "配置模型").click();
        const form = page.getByRole("form", { name: "成员模型" });
        const field = form.getByLabel("模型名称", { exact: true });
        assert.equal(await field.inputValue(), "deepseek-v4.1-flash");
        const options = form.locator("datalist option");
        const defaults = await options.evaluateAll(rows => rows.map(row => row.value));
        assert.ok(defaults.length && !defaults.includes(item));
        await field.fill("manual-draft");
        for (fail of [false, true]) {
          const [response] = await Promise.all([
            page.waitForResponse(r => r.url() === origin + endpoint),
            button(form, "刷新候选").click(),
          ]);
          assert.equal(response.status(), 200);
          const payload = await response.json();
          assert.ok(!JSON.stringify(payload).includes(key));
          assert.equal(payload.source, fail ? "fallback" : "live");
          if (!fail) assert.deepEqual(payload.models, [item]);
          await form.getByText(fail ? /内置候选/ : /实时候选/).first().waitFor();
          const models = await options.evaluateAll(rows => rows.map(row => row.value));
          assert.deepEqual(models, fail ? defaults : [item]);
          assert.equal(await field.inputValue(), "manual-draft");
        }
        await button(form, "取消").click();
        await page.close();
      }
      const latest = await api(base, { token: admin.token });
      assert.equal(latest.members.find(m => m.id === worker.id).model, "deepseek-v4.1-flash");
      assert.deepEqual(errors, []);
      assert.deepEqual(calls, Array(4).fill(["GET", "/v1/models", true]));
      console.log("Member catalog OK: explicit refresh, two layouts, draft isolation, fallback and authorization");
    } finally {
      await browser?.close();
      stub.closeAllConnections();
      stub.close();
    }
  });
}
