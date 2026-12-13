// BR-246/247. Hold the first reply until both queued requests and the
// removal are committed. The provider cannot advance the queue on its own.
import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:http";
import { randomBytes } from "node:crypto";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";
import { accountPages, button } from "./account-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

const secret = () => randomBytes(32).toString("hex");

export async function verifyRemovalQueue({ leave = false, removeAgent = false, purge = false } = {}) {
  await withWebServer(async ({ api, start, stop, login }) => {
    const password = secret();
    const origin = await start({ password });
    const admin = await login("root", password);
    let token = admin.token;
    const { group } = await api("/api/groups", {
      token, body: { name: "Queue", ownerName: "Owner", groupKind: "chat", workspacePath: "" },
    });
    const base = "/api/groups/" + group.id;
    const member = body => api(base + "/members", {
      token, body: { groupId: group.id, roleDescription: "CI", ...body },
    });
    async function person(name) {
      const pass = secret();
      const created = await member({ displayName: name, kind: "user", loginUsername: name, loginPassword: pass });
      return { id: created.id, token: (await login(name, pass)).token };
    }
    const first = await person("departing");
    const second = await person("remaining");
    const marker = "Keep the running reply";
    const errors = [];
    let browser;
    let page;
    const calls = [];
    let release;
    const provider = createServer(async (request, response) => {
      let data = "";
      for await (const chunk of request) data += chunk;
      const text = JSON.parse(data).messages.at(-1)?.content;
      const name = ["holding", "withdrawn", "retained"].find(n => text.includes("ci-" + n));
      calls.push(name);
      const reply = () => {
        response.writeHead(200, { "Content-Type": "application/json" });
        response.end(JSON.stringify({ choices: [{ message: { content: "answer-" + name } }] }));
      };
      if (calls.length === 1) release = reply;
      else reply();
    });
    provider.listen(0, "127.0.0.1");
    await once(provider, "listening");
    try {
      const bot = await member({
        kind: "chatbot", displayName: "Queue Bot", chatbotProvider: "custom",
        apiUrl: "http://127.0.0.1:" + provider.address().port + "/v1",
        apiKey: secret(), model: "deepseek-v4.1-flash",
      });
      const peer = removeAgent ? await member({
        kind: "chatbot", displayName: "SecondBot", chatbotProvider: "custom",
        apiUrl: "http://127.0.0.1:" + provider.address().port + "/v1",
        apiKey: secret(), model: "deepseek-v4.1-flash",
      }) : bot;
      async function post(user, name, target = bot) {
        const { runIds } = await api("/api/messages", {
          token: user.token, body: {
            groupId: group.id, senderMemberId: user.id, content: "@" + target.displayName + " ci-" + name, mentionMemberIds: [target.id],
          },
        });
        assert.equal(runIds.length, 1);
        return runIds[0];
      }
      if (removeAgent) {
        await api("/api/messages", { token: first.token, body: {
          groupId: group.id, senderMemberId: first.id, content: marker, mentionMemberIds: [second.id],
        } });
        browser = await chromium.launch();
        const person = { username: "root", password };
        page = await accountPages({ browser, origin, errors, marker, groupId: group.id })(person, purge);
        token = person.token;
      }
      const active = await post(first, "holding");
      const deadline = performance.now() + 20000;
      while (!release) {
        assert.ok(performance.now() < deadline, "Expected a running model request");
        await delay(50);
      }
      const waiting = await post(first, "withdrawn");
      const other = await post(second, "retained", peer);
      const statuses = async () => {
        const runs = await api(base + "/runs", { token });
        return [active, waiting, other].map(id => runs.find(r => r.id === id)?.status);
      };
      assert.deepEqual(await statuses(), ["running", "queued", "queued"]);
      if (removeAgent) {
        const row = page.locator(purge ? ".wp-m-row" : "button.memberRow").filter({ hasText: "Queue Bot" }).first();
        await row.click();
        const action = button(page, purge ? "从名册清除" : "移出群").first();
        page.once("dialog", dialog => dialog.dismiss());
        await action.click();
        assert.deepEqual(await statuses(), ["running", "queued", "queued"]);
        page.once("dialog", dialog => dialog.accept());
        const url = origin + base + "/members/" + bot.id + (purge ? "/purge" : "");
        const [response] = await Promise.all([
          page.waitForResponse(r => r.url() === url && r.request().method() === "DELETE"), action.click(),
        ]);
        assert.equal(response.status(), 200);
        // The classic detail view replaces the roster until it is closed.
        if (purge) {
          await page.getByText("待移除，当前任务继续执行，结束后生效。", { exact: true }).waitFor();
          assert.equal(await button(page, "从名册清除").count(), 0);
        } else {
          await page.keyboard.press("Escape");
          await row.getByText(/待移除/).first().waitFor();
        }
      } else if (leave) await api(base + "/leave", { token: first.token, body: {} });
      else await api(base + "/members/" + first.id, { method: "DELETE", token });
      if (removeAgent) {
        const pending = await api(base, { token: first.token });
        const retiring = pending.members.find(m => m.id === bot.id);
        assert.ok(retiring?.isActive, "BR-286 retain member until the reply finishes");
        assert.equal(retiring.runtimeStatus, "retiring");
        await api("/api/messages", {
          token: first.token, status: 400, body: {
            groupId: group.id, senderMemberId: first.id, content: "@Queue Bot blocked", mentionMemberIds: [bot.id],
          },
        });
      } else await api(base + "/runs", { token: first.token, status: 403 });
      assert.deepEqual(await statuses(), ["running", "cancelled", "queued"], "BR-246/247 after removal");
      release();
      const finished = performance.now() + 20000;
      const expected = ["completed", "cancelled", "completed"];
      while ((await statuses())[2] !== "completed") {
        assert.ok(performance.now() < finished, "Other member's task did not complete");
        await delay(50);
      }
      assert.deepEqual(await statuses(), expected);
      await stop();
      await start();
      assert.deepEqual(await statuses(), expected);
      assert.deepEqual(calls, ["holding", "retained"]);
      const history = await api(base, { token: second.token });
      if (removeAgent) {
        const former = history.members.find(m => m.id === bot.id);
        if (purge) assert.equal(former, undefined);
        else assert.equal(former?.isActive, false);
        assert.deepEqual(errors, []);
        assert.ok(history.members.some(m => m.id === peer.id && m.isActive));
      }
      for (const [id, expected] of [[active, "answer-holding"], [other, "answer-retained"]]) {
        const message = history.messages.find(m => m.parentRunId === id);
        assert.equal(message?.status, "completed");
        const final = JSON.parse(message.content).parts.filter(p => p.channel === "final");
        assert.deepEqual(final.map(p => p.text), [expected]);
      }
      assert.ok(!history.messages.some(m => m.parentRunId === waiting));
      console.log((removeAgent ? (purge ? "Deferred roster purge" : "Deferred Agent removal") : leave ? "Voluntary departure" : "Removal") + " OK: running task, own waiting task, peer, history and restart");
    } finally {
      await browser?.close();
      provider.close();
      provider.closeAllConnections();
    }
  });
}
