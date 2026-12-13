// Two distinct in-flight requests hold a slot in each group until the
// account update commits. No network requests leave this process.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { createServer } from "node:http";
import { setTimeout as delay } from "node:timers/promises";
import { withWebServer } from "./web-fixture.mjs";

const secret = () => randomBytes(32).toString("hex");
const groups = "/api/groups";

export async function verifyDisabledAccount() {
  await withWebServer(async ({ start, stop, api, login }) => {
    const password = secret();
    await start({ password });
    const root = await login("root", password);
    const token = root.token;
    const credentials = { username: "operator", password: secret() };
    let user;
    const calls = [];
    const provider = createServer(async (request, response) => {
      for await (const _ of request) { /* consume request */ }
      calls.push(response);
    });
    provider.listen(0, "127.0.0.1");
    await once(provider, "listening");
    try {
      const setup = async name => {
        const { group } = await api(groups, {
          token, body: { name, ownerName: "Owner", groupKind: "chat", workspacePath: "" },
        });
        const base = groups + "/" + group.id;
        const add = input => api(base + "/members", {
          token, body: { groupId: group.id, roleDescription: "CI", ...input },
        });
        const member = await add({
          displayName: name + " Operator", kind: "user",
          ...(user ? { existingAuthUserId: user.user_id }
            : { loginUsername: credentials.username, loginPassword: credentials.password }),
        });
        user ??= await login(credentials.username, credentials.password);
        assert.equal(member.authUserId, user.user_id);
        const bot = await add({
          kind: "chatbot", displayName: "Test Bot", chatbotProvider: "custom",
          apiUrl: "http://127.0.0.1:" + provider.address().port + "/v1",
          apiKey: secret(), model: "deepseek-v4.1-flash",
        });
        const dispatch = async tag => {
          const result = await api("/api/messages", { token: user.token, body: {
            groupId: group.id, senderMemberId: member.id,
            content: "@Test Bot " + tag, mentionMemberIds: [bot.id],
          } });
          assert.equal(result.runIds.length, 1);
          return result.runIds[0];
        };
        const active = await dispatch("hold");
        const waiting = await dispatch("cancel");
        const statuses = async () => {
          const runs = await api(base + "/runs", { token });
          return [active, waiting].map(id => runs.find(r => r.id === id)?.status);
        };
        return { statuses, base };
      };
      const a = await setup("First");
      const b = await setup("Second");
      const deadline = performance.now() + 20000;
      while (calls.length < 2) {
        assert.ok(performance.now() < deadline, "Expected a running request in each group");
        await delay(50);
      }
      for (const g of [a, b]) assert.deepEqual(await g.statuses(), ["running", "queued"]);
      const { group: third } = await api(groups, {
        token, body: { name: "Third", ownerName: "Owner", groupKind: "chat", workspacePath: "" },
      });
      const offered = async () => (await api("/api/users/joinable?groupId=" + third.id, { token }))
        .some(u => u.id === user.user_id);
      assert.ok(await offered());
      const target = "/api/admin/accounts/" + user.user_id + "/enabled";
      const enabled = value => api(target, { token, body: { enabled: value } });
      await api(target, { token: user.token, body: { enabled: false }, status: 403 });
      await api("/api/admin/accounts/" + root.user_id + "/enabled", {
        token, body: { enabled: false }, status: 400,
      });
      await enabled(false);
      assert.ok(!(await offered()));
      await api(groups + "/" + third.id + "/members", {
        token, status: 403, body: {
          groupId: third.id, kind: "user", displayName: "Disabled", roleDescription: "CI",
          existingAuthUserId: user.user_id,
        },
      });
      for (const g of [a, b]) {
        await api(g.base, { token: user.token, status: 401 });
        assert.deepEqual(await g.statuses(), ["running", "cancelled"]);
      }
      await api("/api/auth/login", { body: credentials, status: 401 });
      assert.equal(calls.length, 2);
      for (const response of calls) {
        response.writeHead(200, { "Content-Type": "application/json" });
        response.end(JSON.stringify({ choices: [{ message: { content: "original request finished" } }] }));
      }
      const completed = performance.now() + 20000;
      for (const g of [a, b]) {
        while ((await g.statuses())[0] !== "completed") {
          assert.ok(performance.now() < completed, "Disabled user's active run must finish");
          await delay(50);
        }
      }
      await stop();
      await start();
      await api("/api/auth/login", { body: credentials, status: 401 });
      await enabled(true);
      assert.ok(await offered());
      await api(groups, { token: user.token, status: 401 });
      const fresh = await login(credentials.username, credentials.password);
      for (const g of [a, b]) {
        await api(g.base, { token: fresh.token });
        assert.deepEqual(await g.statuses(), ["completed", "cancelled"]);
      }
      assert.equal(calls.length, 2);
      console.log("Disabled account OK: two groups, active requests, revoked login, no queued replay");
    } finally {
      provider.close();
      provider.closeAllConnections();
    }
  });
}
