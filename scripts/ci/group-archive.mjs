// BR-260/263–265. A real ChatBot request stays open until the server
// cancels it. Neither a preview nor stale confirmation may interrupt it.
import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:http";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

async function until(predicate, message) {
  const deadline = performance.now() + 20000;
  while (!await predicate()) {
    assert.ok(performance.now() < deadline, message);
    await delay(50);
  }
}

export async function verifyArchive() {
  await withWebServer(async ({ start, login, api, stop }) => {
    const password = secret();
    const origin = await start({ password });
    const owner = { username: "root", password, ...(await login("root", password)) };
    const { group } = await api("/api/groups", {
      token: owner.token, body: { name: "Archive Exercise", ownerName: "Owner", groupKind: "chat", workspacePath: "" },
    });
    const base = "/api/groups/" + group.id;
    const user = await accounts({ api, login, shared: group, token: owner.token })("archive_reader");
    const apply = (actor, body, status) => api(base + "/archive", {
      token: actor.token, method: "PUT", body, status, label: "BR-264 confirmation",
    });
    const preview = (actor, status = 200) => api(base + "/archive-preview?archived=true", {
      token: actor.token, status, label: "BR-264 preview",
    });
    const marker = "Message before archiving";
    const send = (content, ids = [], status = 200) => api("/api/messages", {
      token: user.token, status, body: { groupId: group.id, senderMemberId: user.id, content, mentionMemberIds: ids },
    });
    const first = await send(marker);
    let calls = 0;
    let disconnected = false;
    const provider = createServer(async (req, res) => {
      let payload = "";
      for await (const chunk of req) payload += chunk;
      calls++;
      if (JSON.parse(payload).model !== "deepseek-v4.1-flash") {
        res.writeHead(400).end();
        return;
      }
      res.on("close", () => { disconnected = true; });
    });
    provider.listen(0, "127.0.0.1");
    await once(provider, "listening");
    const errors = [];
    let browser;
    try {
      const bot = await api(base + "/members", {
        token: owner.token, body: {
          groupId: group.id, kind: "chatbot", displayName: "Archive Bot", roleDescription: "CI",
          chatbotProvider: "custom", apiUrl: "http://127.0.0.1:" + provider.address().port + "/v1",
          model: "deepseek-v4.1-flash", apiKey: secret(),
        },
      });
      const [active] = (await send("@Archive Bot first", [bot.id])).runIds;
      await until(() => calls === 1, "Expected an active request");
      await apply(owner, { archived: true }, 409);
      await preview(user, 403);
      await apply(user, { archived: true }, 403);
      const snapshot = await preview(owner);
      assert.equal(snapshot.running, 1);
      assert.equal(snapshot.queued, 0);
      assert.ok(snapshot.confirmation);
      const [waiting] = (await send("@Archive Bot second", [bot.id])).runIds;
      await apply(owner, { archived: true, confirmation: snapshot.confirmation }, 409);
      const status = async () => {
        const rows = await api(base + "/runs", { token: user.token });
        return [active, waiting].map(id => rows.find(r => r.id === id)?.status);
      };
      assert.deepEqual(await status(), ["running", "queued"]);
      assert.equal(disconnected, false);
      browser = await chromium.launch();
      const open = accountPages({ browser, origin, errors, marker, groupId: group.id });
      const page = await open(owner, false);
      const selector = '[data-archive-id="' + group.id + '"]';
      const requestArchive = page.locator(selector);
      const confirmation = page.getByRole("dialog", { name: "归档群组", exact: true });
      await requestArchive.click();
      await button(confirmation, "取消").click();
      assert.deepEqual(await status(), ["running", "queued"]);
      assert.equal(disconnected, false);
      await requestArchive.click();
      await button(confirmation, "确认归档").click();
      await until(() => disconnected, "Archive did not interrupt the active provider request");
      await page.getByText("本群已归档，仅可查看历史。", { exact: true }).first().waitFor();
      await page.getByText(marker, { exact: true }).first().waitFor();
      assert.deepEqual(await status(), ["cancelled", "cancelled"]);
      await send("no plain messages", [], 403);
      await send("@Archive Bot no new runs", [bot.id], 403);
      await apply(user, { archived: false }, 403);
      await page.close();
      const legacy = await open(owner, true, true);
      await legacy.locator(selector).click();
      await button(legacy.getByRole("dialog", { name: "恢复群组", exact: true }), "确认恢复").click();
      await until(async () => !(await api(base, { token: user.token })).group.archived, "Expected restore");
      await send("normal message after restore");
      assert.equal(calls, 1);
      assert.deepEqual(errors, []);
      await browser.close();
      browser = undefined;
      await stop();
      await start();
      assert.deepEqual(await status(), ["cancelled", "cancelled"]);
      const after = await api(base, { token: user.token });
      assert.ok(after.messages.some(m => m.id === first.message.id && m.content === marker));
      assert.ok(after.messages.some(m => m.content === "normal message after restore"));
      assert.equal(calls, 1);
      console.log("Archive OK: confirmation, conflict, live cancellation, history, restart and restore");
    } finally {
      provider.close();
      provider.closeAllConnections();
      await browser?.close();
    }
  });
}
