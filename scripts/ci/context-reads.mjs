import assert from "node:assert/strict";
import console from "node:console";

// No fake scheduler. Only the provider is controlled so each intermediate
// request can be inspected while the same run holds the group slot.
export async function checkContextReads(rig, token, { groupId, group, worker, manager }) {
  const { api, requests, replies, hold, waiting, takeReply, waitForQueue } = rig;
  const wait = (f) => waitForQueue(token, f, group);
  const post = async (content, member) => {
    const { runIds } = await api("/api/messages", {
      token, body: { groupId, senderMemberId: "ci-goal-owner", content, mentionMemberIds: [member] },
    });
    assert.equal(runIds.length, 1);
    return runIds[0];
  };
  const done = (id) => wait((view) => view.runs.some((r) => r.id === id && r.status === "completed"));
  const read = (kind, query) => "!context-read " + JSON.stringify({ kind, query, limit: 2 });
  replies.push("previous-private-answer");
  await done(await post("原文标记 CI：离线核验。", manager));
  const initial = requests.length;
  replies.push(hold);
  const first = await post("ci-reader-lookup", worker);
  await wait(waiting);
  const payload = () => requests.at(-1).body.messages.map((m) => m.content).join("\n");
  assert.ok(payload().includes("!context-read"), "BR-204: a regular Agent must be able to request knowledge");
  assert.ok(!payload().includes("只使用离线安装包。"));
  const next = await post("ci-after-reader", manager);
  for (const [kind, key, expected] of [
    ["knowledge", "ci-knowledge", "只使用离线安装包。"],
    ["history", "原文标记", "原文标记 CI"],
    ["knowledge", "ci-missing-knowledge", '"items":[]'],
  ]) {
    replies.push(hold);
    takeReply()(read(kind, key));
    const pending = await wait(waiting);
    assert.equal(pending.runs.find((r) => r.id === first).status, "running");
    assert.equal(pending.runs.find((r) => r.id === next).status, "queued");
    assert.ok(payload().includes("[CONTEXT_RESULT]") && payload().includes(expected));
    assert.ok(payload().includes("ci-reader-lookup"));
    assert.doesNotMatch(payload(), /previous-private-answer|ci-after-reader/);
    const output = pending.messages.find((m) => m.parentRunId === first);
    assert.ok(output);
    const part = await api(group + "/messages/" + output.id + "/parts/final", { token });
    assert.doesNotMatch(JSON.stringify([output, part]), /!context-read|CONTEXT_RESULT|只使用离线安装包/);
  }
  replies.push("ci-after-reader-answer");
  takeReply()("ci-lookup-verified");
  const end = await done(next);
  assert.equal(requests.length, initial + 5);
  const result = end.runs.find((run) => run.id === first);
  assert.equal(result.status, "completed");
  assert.deepEqual(result.contextReads, [
    { kind: "knowledge", count: 1 }, { kind: "history", count: 1 }, { kind: "knowledge", count: 0 },
  ]);
  assert.ok(end.messages.find((m) => m.parentRunId === first).content.includes("ci-lookup-verified"));
  assert.doesNotMatch(JSON.stringify(end), /!context-read|CONTEXT_RESULT/);
  assert.ok(!payload().includes("只使用离线安装包。"));
  // A semantically identical request must fail instead of consuming
  // another model invocation. Ordinary failure handling still applies.
  const before = requests.length;
  replies.push(read("knowledge", "ci-knowledge"),
    '!context-read {"query":"CI-KNOWLEDGE","limit":2,"offset":0,"kind":"knowledge"}');
  const repeated = await post("ci-repeat-lookup", worker);
  const failed = await wait((v) => v.queue.pending.some((item) => item.runId === repeated));
  const run = failed.runs.find((r) => r.id === repeated);
  assert.equal(run.status, "failed");
  assert.match(run.errorMessage, /重复/);
  assert.deepEqual(run.contextReads, [{ kind: "knowledge", count: 1 }]);
  assert.doesNotMatch(JSON.stringify(failed), /!context-read|CONTEXT_RESULT/);
  assert.equal(requests.length, before + 2);
  await api(group + "/queue", { token, body: { groupId, action: "skip", runId: repeated } });
  assert.deepEqual(replies, []);
  console.log("Context reads OK: ordinary member, shared knowledge, history, no match, private controls and queue order");
}
