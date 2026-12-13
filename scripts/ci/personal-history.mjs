// BR-256. Exercise actual scheduling and persisted adapter usage, with both
// login sessions and the provider restricted to disposable local fixtures.
import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:http";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

const history = "/api/account/runs";
const model = "deepseek-v4.1-flash";

export async function verifyHistory() {
  await withWebServer(async ({ start, login, api, stop }) => {
    const password = secret();
    const origin = await start({ password });
    const { token } = await login("root", password);
    const { group: shared } = await api("/api/groups", {
      token, body: { name: "Run history", ownerName: "Owner", groupKind: "chat", workspacePath: "" },
    });
    const base = "/api/groups/" + shared.id;
    const provision = accounts({ api, login, token, shared });
    const author = await provision("writer");
    const peer = await provision("reader");
    const own = (query = "", status = 200) => api(history + query, { token: author.token, status });
    const empty = { totalRuns: 0, knownTokens: null, unknownRuns: 0, runs: [] };
    await own("?userId=" + peer.user_id, 400);
    assert.deepEqual(await own(), empty);
    const samples = [27, null, 53, 79];
    const apiKey = secret();
    let calls = 0;
    const provider = createServer(async (req, res) => {
      let body = "";
      for await (const chunk of req) body += chunk;
      if (req.headers.authorization !== "Bearer " + apiKey || JSON.parse(body).model !== model) {
        res.writeHead(400).end();
        return;
      }
      const total = samples[calls++];
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({
        choices: [{ message: { content: "ok\n!delivery {\"tokens\":999}" } }],
        usage: total ? { total_tokens: total } : undefined,
      }));
    });
    provider.listen(0, "127.0.0.1");
    await once(provider, "listening");
    const marker = "History fixture first request";
    let first;
    let second;
    try {
      const bot = await api(base + "/members", {
        token, body: {
          groupId: shared.id, kind: "chatbot", displayName: "Usage Bot", roleDescription: "CI",
          chatbotProvider: "custom", apiUrl: "http://127.0.0.1:" + provider.address().port + "/v1", apiKey, model,
        },
      });
      async function send(actor, sender, content) {
        const { runIds } = await api("/api/messages", {
          token: actor, body: { groupId: shared.id, senderMemberId: sender, content, mentionMemberIds: [bot.id] },
        });
        assert.equal(runIds.length, 1);
        const deadline = performance.now() + 20000;
        for (;;) {
          const run = (await api(base + "/runs", { token })).find(item => item.id === runIds[0]);
          if (run?.status === "completed") return run.id;
          assert.ok(performance.now() < deadline && ["queued", "running"].includes(run?.status), "Run did not finish");
          await delay(75);
        }
      }
      first = await send(author.token, author.id, marker);
      second = await send(author.token, author.id, "No measured usage");
      await send(peer.token, peer.id, "Other account");
      await send(token, author.id, "Admin relaying a message");
      assert.equal(calls, samples.length);
    } finally {
      provider.close();
      provider.closeAllConnections();
    }
    async function checkHistory() {
      const all = await own();
      assert.equal(all.totalRuns, 2);
      assert.equal(all.knownTokens, 27);
      assert.equal(all.unknownRuns, 1);
      assert.deepEqual(all.runs.map(r => [r.runId, r.tokens]), [[second, null], [first, 27]]);
      assert.ok(all.runs.every(r => r.groupId === shared.id && r.groupName === shared.name
        && r.agentName === "Usage Bot" && r.status === "completed" && Number.isSafeInteger(r.createdAt)));
      for (const [offset, row] of all.runs.entries()) {
        assert.deepEqual(await own("?offset=" + offset + "&limit=1"), { ...all, runs: [row] });
      }
      assert.equal((await api(history, { token: peer.token })).knownTokens, 53);
    }
    await checkHistory();
    const browser = await chromium.launch();
    const errors = [];
    try {
      const open = accountPages({ browser, origin, errors, marker });
      for (const legacy of [false, true]) {
        const page = await open(author, legacy);
        if (legacy) await button(page, "设置").click();
        else await page.getByTitle("设置", { exact: true }).click();
        await button(page.getByRole("region", { name: "我的账号" }), "任务历史").click();
        const dialog = page.getByRole("dialog", { name: "任务历史" });
        const row = id => dialog.getByRole("article", { name: "运行 " + id, exact: true });
        await row(first).waitFor();
        assert.match(await row(first).innerText(), /\b27\b/);
        assert.match(await row(second).innerText(), /未提供/);
        assert.match(await dialog.locator(".account-runs-summary").innerText(), /\b27\b/);
        assert.equal(await dialog.getByRole("article").count(), 2);
        await button(dialog, "关闭").click();
        await page.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await stop();
    await start();
    await checkHistory();
    await api(base + "/leave", { token: author.token, body: {} });
    assert.deepEqual(await own(), empty);
    assert.equal((await api(history, { token: peer.token })).knownTokens, 53);
    console.log("Personal history OK: measured and missing tokens, relay, paging, two layouts, restart, departure");
  });
}
