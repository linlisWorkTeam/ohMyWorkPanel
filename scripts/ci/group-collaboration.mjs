import assert from "node:assert/strict";
import console from "node:console";
import { randomBytes } from "node:crypto";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";

// Exercise normal member dispatch, authorization, serial scheduling, projection,
// and restart through HTTP. The provider is the only substituted component.
export async function checkCollaboration({
  api, login, stop, restart, tmp, providerUrl, requests, replies, hold, waiting, takeReply, waitForQueue,
}) {
  let token = await login();
  const make = async (name, manager = false) => {
    const { group: g } = await api("/api/groups", {
      token, body: { name, ownerName: "Owner", groupKind: "chat", workspacePath: "" },
    });
    const path = "/api/groups/" + g.id;
    const bot = await api(path + "/members", {
      token, body: {
        groupId: g.id, kind: "chatbot", chatbotProvider: "custom", displayName: "CI assistant",
        roleDescription: "CI", apiUrl: providerUrl,
        apiKey: randomBytes(24).toString("hex"), model: "deepseek-v4.1-flash",
      },
    });
    let responder = bot.id;
    if (manager) {
      const agent = await api(path + "/members", {
        token, body: { groupId: g.id, kind: "agent", adapter: "mock", displayName: "CI manager", roleDescription: "CI" },
      });
      // Only the test binary maps this mock to the disposable loopback provider.
      const db = new DatabaseSync(join(tmp, "data", "ohmyworkpanel.sqlite3"), { timeout: 5000 });
      try {
        const result = db.prepare(`UPDATE agent_profiles SET (api_url,api_key,model)=(
          SELECT api_url,api_key,model FROM agent_profiles WHERE member_id=?
            AND adapter='chatbot-custom' AND api_url=? AND model='deepseek-v4.1-flash'
          ) WHERE member_id=? AND adapter='mock'`).run(bot.id, providerUrl, agent.id);
        assert.equal(result.changes, 1);
      } finally {
        db.close();
      }
      responder = agent.id;
    }
    await api(path + "/admin", { token, method: "PUT", body: { memberId: responder } });
    return { ...g, path, bot: bot.id };
  };
  const send = (g, content) => api("/api/messages", { token, body: {
    groupId: g.id, senderMemberId: g.ownerMemberId, content, mentionMemberIds: [g.bot],
  } });
  // The same default responder may answer normal chat and originate a
  // request, but cannot approve another group's access to this conversation.
  const source = await make("CI source");
  const probe = await make("CI probe");
  const countBefore = requests.length;
  const question = "ci-default-responder-boundary";
  replies.push("!collab " + JSON.stringify({ group: source.name, scope: "conversation", question }));
  await send(probe, "Ask CI source about " + question);
  const refused = await waitForQueue(token, s => s.collaborations?.some(c => c.question === question), probe.path);
  const blocked = refused.collaborations.find(c => c.question === question);
  assert.equal(blocked.status, "unavailable");
  assert.notEqual(blocked.peerName, source.name);
  const clean = await api(source.path, { token });
  assert.ok(!JSON.stringify(clean).includes(question));
  assert.equal(clean.runs.length, 0);
  assert.equal(requests.length, countBefore + 1);
  replies.push("ci-local-reply");
  const localReply = await api("/api/messages", { token, body: {
    groupId: source.id, senderMemberId: source.ownerMemberId, content: "ci-ordinary", mentionMemberIds: [],
  } });
  await waitForQueue(token, s => s.runs.some(r => r.id === localReply.runIds[0]
    && r.agentMemberId === source.bot && r.status === "completed"), source.path);
  const target = await make("CI target", true);
  const privateNote = "ci-target-only-evidence";
  replies.push("ci-ack");
  const { runIds: [seed] } = await send(target, privateNote);
  await waitForQueue(token, s => s.runs.some(r => r.id === seed && r.status === "completed"), target.path);
  for (const decision of ["accept", "reject"]) {
    const start = requests.length;
    const question = "ci-share-question-" + decision;
    const next = "!collab " + JSON.stringify({ group: target.name, scope: "conversation", question });
    const secret = "ci-internal-rejection-note";
    const summary = "ci-authorized-summary";
    const closed = decision === "accept" ? "accepted" : "rejected";
    assert.equal(replies.length, 0);
    replies.push(next, hold);
    if (decision === "accept") replies.push("ci-returned-" + decision);
    const { runIds: [id] } = await send(source, "Please ask CI target about " + question);
    const sent = await waitForQueue(token, s => s.runs.some(r => r.id === id && r.status === "completed"), source.path);
    const outgoing = sent.collaborations?.find(item => item.question === question);
    assert.equal(outgoing?.status, "pending", "BR-170: sender card missing");
    assert.equal(outgoing.direction, "outgoing");
    assert.equal(outgoing.messageId, sent.runs.find(r => r.id === id).outputMessageId);
    assert.ok(!outgoing.summary);
    assert.ok(!JSON.stringify(sent).includes(privateNote));
    const incoming = await waitForQueue(token, s =>
      waiting() && s.collaborations?.some(item => item.id === outgoing.id), target.path);
    const card = incoming.collaborations.find(item => item.id === outgoing.id);
    assert.equal(card.direction, "incoming");
    assert.equal(card.peerName, source.name);
    assert.notEqual(card.messageId, outgoing.messageId);
    assert.ok(incoming.messages.some(m => m.id === card.messageId));
    const request = JSON.stringify(requests[start + 1].body.messages);
    assert.ok(request.includes(privateNote) && request.includes(question) && request.includes(outgoing.id));
    assert.ok(!JSON.stringify(requests[start].body.messages).includes(privateNote));
    takeReply()("!collab-result " + JSON.stringify({
      requestId: outgoing.id, decision, ...(decision === "accept" ? { summary } : { reason: secret }),
    }));
    const result = await waitForQueue(token, s =>
      s.collaborations?.some(item => item.id === outgoing.id && item.status === closed)
        && (decision === "reject" || s.messages.some(m => m.content === "ci-returned-" + decision)), source.path);
    const receiving = await api(target.path, { token });
    const replyId = receiving.runs.find(r => r.rootMessageId === card.messageId)?.outputMessageId;
    assert.ok(replyId);
    for (const [g, messageId] of [[source, outgoing.messageId], [target, replyId]]) {
      for (const channel of ["thinking", "artifact", "final"]) {
        const part = await api(g.path + "/messages/" + messageId + "/parts/" + channel, { token });
        assert.ok(!part.text.includes("!collab") && !part.text.includes(secret));
      }
    }
    for (const state of [result, receiving]) {
      assert.ok(!JSON.stringify(state).includes(secret));
      const item = state.collaborations.find(item => item.id === outgoing.id);
      assert.equal(item.status, closed);
      assert.equal(item.summary ?? null, decision === "accept" ? summary : null);
    }
    assert.equal(requests.length, start + (decision === "accept" ? 3 : 2), "only an authorized summary resumes the sender");
    const answer = decision === "accept" ? JSON.stringify(requests.at(-1).body.messages) : "";
    assert.ok(!answer.includes(privateNote) && !answer.includes(secret));
    assert.ok(!JSON.stringify(result).includes(privateNote) && !JSON.stringify(result).includes(secret));
    assert.equal(answer.includes(summary), decision === "accept");
  }
  const beforeRestart = requests.length;
  await stop();
  token = await restart();
  for (const g of [target, source]) {
    const state = await api(g.path, { token });
    assert.deepEqual(state.collaborations.map(c => c.status).sort(), ["accepted", "rejected"]);
    assert.ok(!state.runs.some(r => ["running", "queued"].includes(r.status)));
  }
  assert.equal(requests.length, beforeRestart);
  // A model must not turn a near-match in the user's text into a delivery.
  const misdirected = "ci-unaddressed";
  replies.push("!collab " + JSON.stringify({
    group: target.name, scope: "conversation", question: misdirected,
  }));
  await send(source, "Ask CI target-extra about a different request");
  const local = await waitForQueue(token, state =>
    state.collaborations?.some(c => c.question === misdirected), source.path);
  const unavailable = local.collaborations.find(c => c.question === misdirected);
  assert.equal(unavailable.status, "unavailable");
  assert.notEqual(unavailable.peerName, target.name);
  const untouched = await api(target.path, { token });
  assert.equal(untouched.collaborations.length, 2);
  assert.ok(!JSON.stringify(untouched).includes(misdirected));
  assert.equal(requests.length, beforeRestart + 1);
  console.log("Collaboration OK: bilateral cards, permission, return, refusal and restart");

  await checkWaiting();
  await checkRetry();
  await checkDepth();

  async function checkWaiting() {
    // A held slot must outlive the initiating model call. Keep the receiving
    // manager blocked on loopback while a real second demand enters the queue.
    for (const wait of ["hold", "yield"]) {
      const question = "ci-priority-" + wait;
      const startRequest = requests.length;
      assert.equal(replies.length, 0);
      replies.push("!collab " + JSON.stringify({
        group: target.name, scope: "conversation", question, wait,
      }), hold);
      const { runIds: [first] } = await send(source, "Please ask CI target about " + question);
      const sender = await waitForQueue(token, s =>
        s.runs.some(r => r.id === first && r.status === "completed"), source.path);
      const outgoing = sender.collaborations?.find(c => c.question === question);
      assert.equal(outgoing?.waitMode, wait, "BR-171: persist how to wait");
      assert.equal(outgoing.attempt, 1);
      const incoming = await waitForQueue(token, s =>
        waiting() && s.collaborations?.some(c => c.id === outgoing.id), target.path);
      const pending = incoming.collaborations.find(c => c.id === outgoing.id);
      const receiver = incoming.runs.find(r => r.rootMessageId === pending.messageId);
      assert.equal(receiver.status, "running");
      assert.ok(incoming.isolatedCollaborationRunIds.includes(receiver.id));
      const original = takeReply();
      const answer = decision => "!collab-result " + JSON.stringify({ requestId: outgoing.id, ...decision });
      const later = "ci-next-demand-" + wait;
      const independent = "ci-independent-" + wait;
      if (wait === "yield") replies.push(independent);
      const { runIds: [next] } = await send(source, later);
      const checkIndependent = async state => {
        const messageId = state.runs.find(r => r.id === next).outputMessageId;
        assert.ok(state.messages.some(m => m.id === messageId && m.parentRunId === next));
        const final = await api(source.path + "/messages/" + messageId + "/parts/final", { token });
        assert.equal(final.text, independent);
      };
      if (wait === "yield") {
        const state = await waitForQueue(token, s =>
          s.runs.some(r => r.id === next && r.status === "completed"), source.path);
        await checkIndependent(state);
        assert.equal(state.collaborations.find(c => c.id === outgoing.id).status, "pending");
        original(answer({ decision: "reject", reason: "ci-private-note" }));
        await waitForQueue(token, s => s.collaborations.some(c =>
          c.id === outgoing.id && c.status === "rejected"), source.path);
        assert.equal(requests.length, startRequest + 3);
      } else {
        assert.ok((await api(source.path, { token })).runs.some(r => r.id === next && r.status === "queued"));
        replies.push(hold);
        original(answer({ decision: "schedule", priority: "high" }));
        const ordered = await waitForQueue(token, s => waiting() &&
          s.collaborations.some(c => c.id === outgoing.id && c.priority === "high"), target.path);
        assert.equal(ordered.collaborations.filter(c => c.id === outgoing.id).length, 1);
        assert.equal(ordered.collaborations.find(c => c.id === outgoing.id).attempt, 1);
        assert.equal(requests.length, startRequest + 3);
        assert.ok((await api(source.path, { token })).runs.some(r => r.id === next && r.status === "queued"));
        replies.push("ci-resumed-held-request", independent);
        takeReply()(answer({ decision: "accept", summary: "ci-summary-for-held" }));
        const state = await waitForQueue(token, s =>
          s.runs.some(r => r.id === next && r.status === "completed"), source.path);
        assert.equal(state.collaborations.find(c => c.id === outgoing.id).status, "accepted");
        await checkIndependent(state);
        assert.ok(state.messages.some(m => m.content === "ci-resumed-held-request"));
        assert.equal(requests.length, startRequest + 5);
        assert.ok(JSON.stringify(requests[startRequest + 3].body.messages).includes("ci-summary-for-held"));
        assert.ok(JSON.stringify(requests[startRequest + 4].body.messages).includes(later));
      }
    }
    console.log("Collaboration wait OK: hold, priority, resume before queued work, and yield");
  }

  async function checkRetry() {
    // Simulate the local service being offline through a backoff interval.
    // Only the clock in this throwaway DB changes. The actual second dispatch
    // must come from the server and a manual action must consume its own ticket.
    const busyQuestion = "ci-temporary-busy";
    const callCount = requests.length;
    replies.push("!collab " + JSON.stringify({
      group: target.name, scope: "version", question: busyQuestion, wait: "hold",
    }), hold);
    const { runIds: [busyRun] } = await send(source, "Ask CI target about " + busyQuestion);
    const busyTarget = await waitForQueue(token, s => waiting() &&
      s.collaborations.some(c => c.question === busyQuestion), target.path);
    const requestId = busyTarget.collaborations.find(c => c.question === busyQuestion).id;
    const replyBusy = "!collab-result " + JSON.stringify({ requestId, decision: "busy", reason: "ci-private-busy" });
    takeReply()(replyBusy);
    const pending = await waitForQueue(token, s => s.collaborations.some(c =>
      c.id === requestId && c.status === "retrying"), source.path);
    const card = s => s.collaborations.find(c => c.id === requestId);
    assert.ok(card(pending).nextRetryAt > 0);
    assert.ok(!JSON.stringify(pending).includes("ci-private-busy"));
    await stop();
    const fixture = new DatabaseSync(join(tmp, "data", "ohmyworkpanel.sqlite3"));
    try {
      const due = fixture.prepare(`UPDATE app_settings SET value=json_set(value,'$.timing.next_retry_at',1)
        WHERE key=? AND json_extract(value,'$.status')='retrying'
        AND json_extract(value,'$.timing.next_retry_at')=?`);
      assert.equal(due.run("a2a.context." + requestId, card(pending).nextRetryAt).changes, 1);
    } finally {
      fixture.close();
    }
    replies.push(replyBusy);
    token = await restart();
    const manual = async (attempt) => card(await waitForQueue(token, s =>
      card(s)?.status === "manual" && card(s).attempt === attempt, source.path));
    const firstDecision = await manual(2);
    assert.equal(firstDecision.runId, busyRun);
    assert.ok(firstDecision.decisionId);
    assert.equal(requests.length, callCount + 3);
    assert.ok(!card(await api(target.path, { token })).decisionId);
    const resolveBusy = (action, decisionId, status) => api(source.path + "/queue", {
      token, status, body: { groupId: source.id, action, runId: busyRun, decisionId },
    });
    replies.push(replyBusy);
    await resolveBusy("collab_retry", firstDecision.decisionId);
    const secondDecision = await manual(3);
    assert.ok(secondDecision.decisionId && secondDecision.decisionId !== firstDecision.decisionId);
    await resolveBusy("collab_end", firstDecision.decisionId, 400);
    await resolveBusy("collab_end", secondDecision.decisionId);
    await resolveBusy("collab_retry", secondDecision.decisionId, 400);
    for (const g of [source, target]) {
      const state = await api(g.path, { token });
      assert.equal(card(state).status, "ended");
      assert.equal(state.collaborations.filter(c => c.id === requestId).length, 1);
      assert.ok(!JSON.stringify(state).includes("ci-private-busy"));
    }
    assert.equal(requests.length, callCount + 4);
    console.log("Collaboration retry OK: backoff across restart, only one automatic retry, manual tickets and replay");
  }

  async function checkDepth() {
    // Three edges. Every intermediate manager must explicitly authorize its own
    // summary. Reuse the same four groups to detect accidental cross-request reuse.
    const third = await make("CI third", true);
    const fourth = await make("CI fourth", true);
    const peers = [source, target, third, fourth];
    const note = "ci-depth-fourth-original";
    replies.push("ci-ack-depth");
    const { runIds: [initial] } = await send(fourth, note);
    await waitForQueue(token, s => s.runs.some(r => r.id === initial && r.status === "completed"), fourth.path);
    const via = [third.name, fourth.name];
    const summaries = ["ci-share-from-B", "ci-share-from-C", "ci-share-from-D"];
    const stateFor = g => api(g.path, { token });
    const heldAnswer = (requestId, decision, fields = {}) => {
      const reply = takeReply();
      reply("!collab-result " + JSON.stringify({ requestId, decision, ...fields }));
    };
    for (const approve of [true, false]) {
      const question = approve ? "ci-depth-share" : "ci-depth-decline";
      const invocation = "!collab " + JSON.stringify({
        group: target.name, scope: "conversation", question, via, wait: "hold",
      });
      const getCards = s => (s.collaborations || []).filter(c => c.question === question);
      const current = requests.length;
      replies.push(invocation, hold);
      const { runIds: [id] } = await send(source, "Ask CI target then CI third then CI fourth about " + question);
      const sent = await waitForQueue(token, s => s.runs.some(r => r.id === id && r.status === "completed"), source.path);
      assert.equal(getCards(sent)[0]?.depth, 1, "BR-175: first authorized hop missing");
      const ids = [];
      for (const i of [0, 1, 2]) {
        const parent = peers[i];
        const child = peers[i + 1];
        const received = await waitForQueue(token, s => waiting() &&
          getCards(s).some(c => c.direction === "incoming"), child.path);
        const incoming = getCards(received).find(c => c.direction === "incoming");
        const sending = getCards(await stateFor(parent)).find(c => c.direction === "outgoing");
        assert.equal(incoming.id, sending.id);
        assert.equal(incoming.depth, i + 1);
        assert.equal(incoming.peerName, parent.name);
        assert.equal(sending.peerName, child.name);
        assert.ok(!ids.includes(incoming.id));
        ids.push(incoming.id);
        const prompt = JSON.stringify(requests.at(-1).body.messages);
        assert.ok(prompt.includes(incoming.id) && prompt.includes(question));
        assert.equal(prompt.includes(note), i === 2);
        if (i < 2) {
          assert.ok(prompt.includes("forward"));
          replies.push(hold);
          heldAnswer(incoming.id, "forward");
        }
      }
      assert.equal(requests.length, current + 4);
      for (const i of [0, 1]) {
        const outgoing = getCards(await stateFor(peers[i])).find(c => c.direction === "outgoing");
        assert.equal(outgoing.status, "forwarded");
        assert.ok(!outgoing.summary);
      }
      if (approve) {
        for (const i of [2, 1, 0]) {
          if (i !== 2) {
            await waitForQueue(token, s => waiting() &&
              getCards(s).some(c => c.id === ids[i + 1] && c.status === "accepted"), peers[i + 1].path);
            const prompt = JSON.stringify(requests.at(-1).body.messages);
            assert.ok(prompt.includes(ids[i]) && prompt.includes(summaries[i + 1]));
            assert.ok(!prompt.includes(note));
            if (i === 0) assert.ok(!prompt.includes(summaries[2]));
          }
          replies.push(i === 0 ? "ci-final-depth" : hold);
          heldAnswer(ids[i], "accept", { summary: summaries[i] });
        }
        const delivered = await waitForQueue(token, s =>
          s.messages.some(m => m.content === "ci-final-depth"), source.path);
        assert.equal(getCards(delivered)[0].summary, summaries[0]);
        assert.equal(requests.length, current + 7);
        const prompt = JSON.stringify(requests.at(-1).body.messages);
        assert.ok(prompt.includes(summaries[0]) && !prompt.includes(summaries[1]) &&
          !prompt.includes(summaries[2]) && !prompt.includes(note));
      } else {
        heldAnswer(ids[2], "reject", { reason: "ci-private-depth-reason" });
        await waitForQueue(token, s => ["rejected", "unavailable"].includes(getCards(s)[0]?.status), source.path);
        assert.equal(requests.length, current + 4);
      }
      for (const [i, peer] of peers.entries()) {
        const state = await stateFor(peer);
        const cards = getCards(state);
        assert.equal(cards.length, i === 0 || i === 3 ? 1 : 2);
        assert.equal(new Set(cards.map(c => c.messageId)).size, cards.length);
        for (const c of cards) {
          assert.ok(state.messages.some(m => m.id === c.messageId));
          if (approve) assert.equal(c.summary, summaries[c.depth - 1]);
          else assert.ok(!c.summary);
        }
        const json = JSON.stringify(state);
        assert.ok(!json.includes("ci-private-depth-reason"));
        if (i < 3) assert.ok(!json.includes(note));
        if (i < 2) assert.ok(!json.includes(summaries[2]));
        if (i === 0) assert.ok(!json.includes(summaries[1]));
      }
      assert.equal(replies.length, 0);
    }
    await stop();
    token = await restart();
    const after = await stateFor(source);
    assert.equal(after.collaborations.find(c => c.question === "ci-depth-share").summary, summaries[0]);
    assert.ok(!after.runs.some(r => ["running", "queued"].includes(r.status)));
    // Name and ID aliases must not create a loop. A fourth hop or a
    // destination missing from the user's request invalidates the route.
    // Use a fresh source to keep this fixture below the ordinary chat
    // compaction threshold. The script here models deliveries, not summaries.
    const outsider = await make("CI origin");
    const fifth = await make("CI fifth", true);
    const invalid = [
      ["ci-cycle", [third.name, target.id], "CI target, CI third and " + target.id],
      ["ci-too-many", [...via, fifth.name], "CI target, CI third, CI fourth and CI fifth"],
      ["ci-invented", via, "CI target and CI third"],
    ];
    const count = requests.length;
    for (const [question, route, mentioned] of invalid) {
      replies.push("!collab " + JSON.stringify({ group: target.name, question, via: route, scope: "version" }));
      const { runIds: [runId] } = await send(outsider, "Consult " + mentioned + " about " + question);
      const result = await waitForQueue(token, s => s.runs.some(r =>
        r.id === runId && r.status === "completed"), outsider.path);
      assert.ok(!(result.collaborations || []).some(c => c.question === question && c.status !== "unavailable"));
      for (const other of [target, third, fourth, fifth]) {
        assert.ok(!JSON.stringify(await stateFor(other)).includes(question));
      }
    }
    assert.equal(requests.length, count + invalid.length);
    console.log("Collaboration depth OK: three hops, adjacent approvals, refusal, restart and no transitive disclosure");
  }
}
