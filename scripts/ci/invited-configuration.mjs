import assert from "node:assert/strict";
import { join } from "node:path";
import { stat } from "node:fs/promises";
import { randomBytes } from "node:crypto";
import { createServer } from "node:http";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";

export async function assertNoHostConfiguration(api, dir, token, memberId) {
  const settings = await api("/api/settings", { token });
  const member = "/api/members/" + memberId;
  const requests = [
    ["/api/fs/list?path=" + encodeURIComponent(dir), "GET"],
    ["/api/fs/mkdir", "POST", { parent: dir, name: "denied-folder" }],
    [member + "/model", "PUT", { model: "denied-model" }],
    [member + "/workspace", "PUT", { workspacePath: dir }],
    ["/api/settings", "PUT", { ...settings, maxConcurrentRuns: settings.maxConcurrentRuns === 1 ? 2 : 1 }],
    ["/api/ocr", "POST", { imagePath: join(dir, "not-an-image") }],
  ];
  for (const [path, method, body] of requests) {
    await api(path, { token, method, body, status: 403, label: "BR-217/218 " + method + " " + path.split("?")[0] });
  }
  await assert.rejects(stat(join(dir, "denied-folder")), { code: "ENOENT" });
  assert.deepEqual(await api("/api/settings", { token }), settings);
}

async function checkPersonalControls({ api, bot, target, sender, token, peer, runs, readBlocked }) {
  const post = await api("/api/messages", {
    token, body: {
      groupId: target.id, senderMemberId: sender, content: "@Shared Bot ci-member-stop", mentionMemberIds: [bot.id],
    },
  });
  assert.equal(post.runIds.length, 1);
  const id = post.runIds[0];
  const run = "/api/runs/" + id;
  const deadline = performance.now() + 15000;
  while (!readBlocked()) {
    assert.ok(performance.now() < deadline, "Expected local provider to receive a member request");
    await delay(50);
  }
  const status = async actor => (await api(runs, { token: actor })).find(r => r.id === id)?.status;
  assert.equal(await status(peer.token), "running");
  await api(run + "/cancel", { token: peer.token, body: {}, status: 403, label: "BR-229: peer stop" });
  assert.equal(await status(token), "running");
  assert.ok(!readBlocked().destroyed);
  const closed = once(readBlocked(), "close", { signal: AbortSignal.timeout(10000) });
  await Promise.all([api(run + "/cancel", { token, body: {} }), closed]);
  assert.equal(await status(token), "cancelled");
  await api(run + "/retry", { token: peer.token, body: {}, status: 403, label: "BR-229: peer retry" });
  assert.equal((await api(runs, { token })).filter(r => r.rootMessageId === post.message.id).length, 1);
}

async function checkPersonalFeedback({ api, answer, sender, token, peer }) {
  const path = "/api/messages/" + answer;
  const read = (actor, member, status = 200) => api(path + "/feedback?member_id=" + member, { token: actor, status });
  const submit = (actor, vote, status = 200) => api(path + "/vote", {
    token: actor, body: { member_id: sender, vote }, status,
  });
  assert.deepEqual(await submit(token, "up"), { up: 1, down: 0, myVote: "up" });
  await read(peer.token, sender, 403);
  await submit(peer.token, "down", 403);
  assert.deepEqual(await read(token, sender), { up: 1, down: 0, myVote: "up" });
  return async () => {
    await read(token, sender, 403);
    await submit(token, null, 403);
  };
}

export async function verifySharedConfiguration({ api, dir, admin, target, sender, token, peer }) {
  const adminToken = admin.token;
  const allowed = await api("/api/fs/mkdir", {
    token: adminToken, body: { parent: dir, name: "admin-folder" },
  });
  assert.ok((await stat(join(dir, "admin-folder"))).isDirectory());
  const listing = await api("/api/fs/list?path=" + encodeURIComponent(allowed.path), { token: adminToken });
  assert.ok(listing.path.endsWith("admin-folder"));
  await api("/api/ocr", { token: adminToken, body: {}, status: 400 });
  const settings = await api("/api/settings", { token: adminToken });
  await api("/api/settings", { token: adminToken, method: "PUT", body: settings });
  const base = "/api/groups/" + target.id;
  const apiKey = randomBytes(32).toString("hex");
  const model = "deepseek-v4.1-flash";
  const observed = [];
  let blocked;
  const report = { files: ["invited.txt"], diff: "+shared profile", tests: ["local check"] };
  const provider = createServer(async (request, response) => {
    let payload = "";
    for await (const chunk of request) payload += chunk;
    const body = JSON.parse(payload);
    if (body.messages.at(-1)?.content.includes("ci-member-stop")) {
      blocked = response;
      return;
    }
    observed.push({
      endpoint: request.url === "/v1/chat/completions",
      model: body.model === model, credential: request.headers.authorization === "Bearer " + apiKey,
      text: body.messages.at(-1)?.content.includes("ci-member-request"),
    });
    response.writeHead(200, { "Content-Type": "application/json" });
    const content = "ci-member-reply\n!delivery " + JSON.stringify(report);
    response.end(JSON.stringify({ choices: [{ message: { content } }] }));
  });
  provider.listen(0, "127.0.0.1");
  await once(provider, "listening");
  try {
    const bot = await api(base + "/members", {
      token: admin.token, body: {
        groupId: target.id, kind: "chatbot", displayName: "Shared Bot", roleDescription: "CI",
        chatbotProvider: "custom", apiUrl: "http://127.0.0.1:" + provider.address().port + "/v1", apiKey, model,
      },
    });
    await api("/api/members/" + bot.id + "/model", { token: adminToken, method: "PUT", body: { model } });
    await assertNoHostConfiguration(api, dir, token, bot.id);
    const members = await api(base + "/members", { token });
    assert.ok(!JSON.stringify(members).includes(apiKey));
    assert.equal(members.find(m => m.id === bot.id).model, model);
    const post = await api("/api/messages", {
      token, body: { groupId: target.id, senderMemberId: sender, content: "@Shared Bot ci-member-request", mentionMemberIds: [bot.id] },
    });
    assert.equal(post.runIds.length, 1);
    const id = post.runIds[0];
    const runs = base + "/runs";
    const detail = "/api/runs/" + id;
    const deadline = performance.now() + 20000;
    for (;;) {
      const run = (await api(runs, { token })).find(item => item.id === id);
      if (run?.status === "completed") break;
      assert.ok(performance.now() < deadline && ["queued", "running"].includes(run?.status), "Member run did not finish");
      await delay(75);
    }
    assert.deepEqual(observed, [{ endpoint: true, model: true, credential: true, text: true }]);
    const state = await api(base, { token });
    assert.ok(!JSON.stringify(state).includes(apiKey));
    assert.ok(state.messages.some(m => m.content === "ci-member-reply"));
    const delivery = await api(detail + "/delivery", { token });
    assert.equal(delivery.reported.diff, report.diff);
    assert.deepEqual(delivery.reported.files, report.files);
    assert.ok(Array.isArray(await api(detail + "/phases", { token })));
    await api(runs + "/active", { token });
    const answer = state.messages.find(m => m.content === "ci-member-reply").id;
    await checkPersonalControls({ api, bot, target, sender, token, peer, runs, readBlocked: () => blocked });
    const checkRemovedFeedback = await checkPersonalFeedback({ api, answer, sender, token, peer });
    return async () => {
      await checkRemovedFeedback();
      for (const path of [runs, runs + "/active", detail + "/delivery", detail + "/phases"]) {
        await api(path, { token, status: 403, label: "BR-237: removed member" });
      }
      await assertNoHostConfiguration(api, dir, token, bot.id);
    };
  } finally {
    provider.close();
    provider.closeAllConnections();
  }
}
