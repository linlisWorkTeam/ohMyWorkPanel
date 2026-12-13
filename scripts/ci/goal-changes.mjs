import assert from "node:assert/strict";
import console from "node:console";

export async function checkChanges(rig, token, { groupId, group, manager }) {
  const { api, requests, replies, hold, waiting, takeReply, waitForQueue, stop, restart } = rig;
  const objective = "ci-goal-original";
  const goal = await api(group + "/goals", { token, body: { groupId, objective } });
  const path = "/api/goals/" + goal.id;
  const post = (action, body = {}, status = 200) => api(path + "/" + action, { token, body, status });
  const read = () => api(path, { token });
  const wait = (predicate) => waitForQueue(token, predicate, path);
  const send = async (content, explicit) => {
    replies.push(hold);
    const { runIds } = await api("/api/messages", {
      token, body: {
        groupId, senderMemberId: "ci-goal-owner", content,
        mentionMemberIds: explicit ? [manager] : [],
      },
    });
    assert.equal(runIds.length, 1);
    await wait(waiting);
    const prompt = requests.at(-1).body.messages.map((m) => m.content).join("\n");
    assert.ok(prompt.includes(content), "UTF-8 including CJK, quotes and path separators must survive transport");
    assert.ok(prompt.includes(goal.id), "BR-191: ordinary requests need a scoped goal");
    const marker = prompt.match(/\[GOAL_CHANGE\] ([^\n]+)/);
    assert.ok(marker);
    const { requestId, goals } = JSON.parse(marker[1]);
    assert.ok(goals.some((candidate) => candidate.goalId === goal.id));
    assert.ok(requestId);
    return { requestId, run: runIds[0], reply: takeReply() };
  };
  const propose = async (content, action, extra = {}, explicit = false) => {
    const { requestId, run, reply } = await send(content, explicit);
    reply("ci-discussed\n!goal-change " + JSON.stringify({
      requestId, goalId: goal.id, action, plan: "ci-updated-plan", ...extra,
    }));
    const view = await waitForQueue(token, (v) =>
      v.runs.some((r) => r.id === run && r.status === "completed"), group);
    const message = view.messages.find((m) => m.parentRunId === run);
    assert.ok(message);
    assert.ok(!JSON.stringify(view).includes(requestId));
    assert.doesNotMatch(message.content, /!goal-change/);
    const part = await api(group + "/messages/" + message.id + "/parts/final", { token });
    assert.ok(!part.text.includes(requestId));
    const pending = (await read()).brief?.proposal;
    assert.ok(pending?.decisionId);
    assert.equal(pending.action, action);
    assert.equal(pending.canApply, true);
    return pending.decisionId;
  };
  const decide = (decisionId, decision = "apply", status = 200) =>
    post("change", { goalId: goal.id, decisionId, decision }, status);
  await post("start");
  const first = await propose('先暂停当前目标，等我核对 "C:\\工作区" 🧪。', "pause");
  assert.equal((await read()).status, "active");
  assert.equal((await decide(first, "reject")).status, "active");
  await decide(first, "apply", 400);
  replies.push("[EVIDENCE] ci-original-criteria\n[GOAL:MET]");
  await post("advance");
  const old = await wait((g) => g.status === "awaiting_acceptance");
  const revision = await propose("把目标改成检查 Windows，要求离线通过，不用外网。", "revise", {
    objective: "ci-check-windows", criteria: "ci-pass-offline", constraints: "ci-no-network",
  }, true);
  assert.equal((await read()).objective, objective);
  const changed = await decide(revision);
  assert.equal(changed.objective, "ci-check-windows");
  assert.equal(changed.status, "paused");
  assert.equal(changed.brief.criteria, "ci-pass-offline");
  assert.equal(changed.brief.constraints, "ci-no-network");
  await decide(revision, "apply", 400);
  await post("acceptance", { goalId: goal.id, decisionId: old.acceptance.decisionId, decision: "accept" }, 400);
  assert.equal((await decide(await propose("可以继续刚才的目标了。", "resume"))).status, "active");
  replies.push("ci-windows-started\n[GOAL:PROGRESS]");
  await post("advance");
  await wait((g) => g.rounds.length === 2 && !g.inFlightRunId);
  const next = requests.at(-1).body.messages.at(-1).content;
  for (const value of ["ci-check-windows", "ci-pass-offline", "ci-no-network", "ci-updated-plan"]) {
    assert.ok(next.includes(value), "BR-192: recompute with the confirmed plan");
  }
  const abort = await propose("终止当前目标。", "abort");
  await stop();
  token = await restart();
  await decide(abort, "apply", 400);
  assert.equal((await read()).status, "paused");
  assert.equal((await decide(await propose("确认不用再做了，请提出终止这个目标。", "abort"))).status, "aborted");
  assert.deepEqual(replies, []);
  console.log("Goal conversation OK: scope, proposal, reject, replan, old evidence, restart and abort");
}
