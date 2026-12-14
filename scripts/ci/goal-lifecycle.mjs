import { checkKnowledge } from "./project-knowledge.mjs";
import { checkChanges } from "./goal-changes.mjs";
import assert from "node:assert/strict";
import console from "node:console";
import { randomBytes } from "node:crypto";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";

const groupId = "ci-goal-project";
const group = "/api/groups/" + groupId;

// Only configure the isolated, stopped test server. Its manager uses the
// real HTTP adapter with a random test credential and a loopback transport.
async function prepare({ api, tmp, stop, restart, providerUrl }) {
  await stop();
  const path = join(tmp, "data", "ohmyworkpanel.sqlite3");
  const db = new DatabaseSync(path);
  try {
    db.prepare(`INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
      VALUES(?, 'Goals', ?, 'ci-goal-owner', 1, 'project')`).run(groupId, tmp);
    db.prepare(`INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
      VALUES('ci-goal-owner', ?, 'user', 'Owner', '', '', 1, 'seed-user-root')`).run(groupId);
  } finally {
    db.close();
  }
  const token = await restart();
  const add = (member) => api(group + "/members", {
    token, body: { groupId, roleDescription: "CI", ...member },
  });
  const { id: manager } = await add({ kind: "agent", adapter: "mock", displayName: "Goal Manager" });
  const workers = [];
  for (const displayName of ["Goal Worker A", "Goal Worker B"]) {
    const worker = await add({ kind: "agent", adapter: "mock", displayName });
    workers.push(worker.id);
  }
  const { id: transport } = await add({
    kind: "chatbot", chatbotProvider: "custom", displayName: "Goal HTTP",
    apiUrl: providerUrl, apiKey: randomBytes(24).toString("hex"), model: "deepseek-v4.1-flash",
  });
  await stop();
  const config = new DatabaseSync(path);
  try {
    const result = config.prepare(`UPDATE agent_profiles SET (api_url,api_key,model)=(
      SELECT api_url,api_key,model FROM agent_profiles WHERE member_id=?
        AND adapter='chatbot-custom' AND api_url=? AND model='deepseek-v4.1-flash'
      ) WHERE member_id IN (?,?,?) AND adapter='mock'`).run(transport, providerUrl, manager, ...workers);
    assert.equal(result.changes, 3);
    config.prepare("UPDATE groups SET admin_member_id=? WHERE id=?").run(manager, groupId);
  } finally {
    config.close();
  }
  return { token: await restart(), workers, manager, transport };
}

async function checkReadOnlyMember(api, token, goalId, receipt) {
  const username = "goalreader";
  const password = randomBytes(24).toString("hex");
  const member = await api(group + "/members", {
    token, body: {
      groupId, kind: "user", displayName: "Goal reader", roleDescription: "",
      loginUsername: username, loginPassword: password,
    },
  });
  const reader = await api("/api/auth/login", { body: { username, password } });
  assert.equal(reader.isAdmin, false);
  const path = "/api/goals/" + goalId;
  const auth = { token: reader.token };
  assert.deepEqual((await api(path, auth)).acceptance, receipt);
  const denied = { ...auth, status: 403 };
  await api(path + "/acceptance", {
    ...denied, body: { goalId, decisionId: receipt.decisionId, decision: "accept" },
  });
  for (const action of ["approve", "abort", "advance", "pause", "start", "auto-advance"]) {
    await api(path + "/" + action, { ...denied, body: { enabled: true } });
  }
  await api(group + "/members/" + member.id, { token, method: "DELETE" });
  await api(path, denied);
  assert.deepEqual((await api(path, { token })).acceptance, receipt);
}

export async function checkGoals(rig) {
  const { api, stop, restart, requests, waitForQueue, replies, hold, waiting, takeReply } = rig;
  const seed = await prepare(rig);
  let token = seed.token;
  const create = (props, status = 200) => api(group + "/goals", {
    token, body: { groupId, objective: "ci-goal-verify", ...props }, status,
  });
  const { activeVersionId: versionId } = await api(group + "/version-board", { token });
  assert.ok(versionId);
  const draft = await create({ requireApprovalEachRound: true });
  assert.equal(draft.status, "draft");
  assert.equal(draft.budget.maxRounds, 0);
  assert.ok(Object.values(draft.budget).every((limit) => limit === 0));
  assert.equal(draft.autoAdvance, false);
  assert.equal(draft.versionId, null);
  await create({ versionId: "unknown" }, 400);
  const other = await create({ versionId });
  assert.equal(other.versionId, versionId);
  const path = "/api/goals/" + draft.id;
  const post = (action, status = 200, body = {}, id = draft.id) =>
    api("/api/goals/" + id + "/" + action, { token, body, status });
  const single = () => post("start", 400, {}, other.id);
  const read = () => api(path, { token });
  const wait = (status) => waitForQueue(token, (goal) => goal.status === status, path);
  assert.equal((await post("start")).status, "active");
  await single();
  assert.deepEqual(replies, []);
  const count = requests.length;
  replies.push(hold);
  const launched = await post("advance");
  assert.ok(launched.inFlightRunId);
  await waitForQueue(token, waiting, path);
  await post("advance", 400);
  assert.equal((await read()).inFlightRunId, launched.inFlightRunId);
  takeReply()("ci-build-started\n[GOAL:PROGRESS]");
  await wait("awaiting_approval");
  assert.equal(requests.length, count + 1);
  await single();
  assert.equal((await post("approve")).status, "active");
  const round = async (content, status) => {
    replies.push(content);
    await post("advance");
    const result = await wait(status);
    assert.equal(result.inFlightRunId, null);
    return result;
  };
  const met = "[EVIDENCE] ci-build-ok\n[GOAL:MET]";
  const first = (await round(met, "awaiting_acceptance")).acceptance;
  assert.deepEqual(first.evidence, ["ci-build-ok"]);
  const goalNotice = async (id, kind) => {
    const list = await api("/api/notifications", { token });
    const item = list.find(event => event.objectId === id && event.kind === kind);
    assert.ok(item, "Missing notification " + kind);
    assert.equal(JSON.stringify(item).includes("ci-build-ok"), false);
    return "/api/notifications/" + item.id + "/target";
  };
  const receiptPath = await goalNotice(draft.id, "goal_acceptance");
  assert.equal((await api(receiptPath, { token })).decisionId, first.decisionId);
  assert.equal(first.roundIndex, 1);
  assert.ok(first.decisionId);
  await checkReadOnlyMember(api, token, draft.id, first);
  await single();
  await post("approve", 400);
  const decide = (ticket, decision, status = 200, goalId = draft.id) =>
    post("acceptance", status, { goalId, decisionId: ticket.decisionId, decision });
  await decide(first, "accept", 400, other.id);
  await stop();
  token = await restart();
  assert.deepEqual((await read()).acceptance, first);
  assert.equal((await decide(first, "return")).status, "paused");
  await api(receiptPath, { token, status: 404 });
  await decide(first, "accept", 400);
  const resumed = await post("start");
  assert.equal(resumed.acceptance, null);
  assert.deepEqual(resumed.rounds[first.roundIndex].evidence, first.evidence);
  for (const content of ["[GOAL:MET]", "> [EVIDENCE] test\n> [GOAL:MET]", "ci-need-help\n[GOAL:PAUSE]"]) {
    const paused = await round(content, "paused");
    assert.ok(paused.pauseReason);
    assert.equal(paused.acceptance, null);
    await post("start");
  }
  const second = (await round(met, "awaiting_acceptance")).acceptance;
  assert.notEqual(second.decisionId, first.decisionId);
  const nextNotice = await goalNotice(draft.id, "goal_acceptance");
  assert.notEqual(nextNotice, receiptPath);
  assert.equal((await api(nextNotice, { token })).decisionId, second.decisionId);
  await decide(first, "accept", 400);
  assert.equal((await decide(second, "accept")).status, "completed");
  await decide(second, "accept", 400);
  await api(nextNotice, { token, status: 404 });
  const finishedNotice = await goalNotice(draft.id, "goal_completed");
  // Crash while the first automatically scheduled round has an open
  // provider request. Recovery must not replay it or lose the binding.
  replies.push(hold);
  await post("auto-advance", 200, { enabled: true }, other.id);
  await post("start", 200, {}, other.id);
  const running = await waitForQueue(token, waiting, "/api/goals/" + other.id);
  assert.ok(running.inFlightRunId);
  assert.equal(running.versionId, versionId);
  const total = requests.length;
  await stop();
  takeReply();
  token = await restart();
  const recovered = await api("/api/goals/" + other.id, { token });
  assert.equal(recovered.status, "paused");
  assert.ok(recovered.pauseReason);
  assert.equal(recovered.autoAdvance, true);
  assert.equal(recovered.inFlightRunId, null);
  assert.deepEqual(recovered.rounds, []);
  assert.equal(recovered.versionId, versionId);
  const complete = await read();
  assert.equal(complete.status, "completed");
  assert.equal(await goalNotice(draft.id, "goal_completed"), finishedNotice);
  assert.deepEqual(complete.acceptance, second);
  assert.deepEqual(complete.rounds[first.roundIndex].evidence, first.evidence);
  assert.equal(requests.length, total);
  await post("auto-advance", 200, { enabled: false }, other.id);
  await post("start", 200, {}, other.id);
  assert.equal((await post("abort", 200, {}, other.id)).status, "aborted");
  await goalNotice(other.id, "goal_aborted");
  await post("start", 400, {}, other.id);
  await checkAssignments(rig, token, seed.workers);
  await checkBotAdvice(rig, token, seed);
  await checkChanges(rig, token, { groupId, group, manager: seed.manager });
  await checkKnowledge(rig, { groupId, group, manager: seed.manager, worker: seed.workers[0] });
  console.log("Goals OK: manager, single flight, evidence, user acceptance, replay and cold restart");
  return { path, receipt: second, manager: seed.manager };
}

// Keep failure/retry/redirect observable through the actual HTTP runtime.
// A worker cannot mark the goal complete even when it includes a verdict.
async function checkAssignments(rig, token, workers) {
  const { api, requests, replies, hold, waiting, takeReply, waitForQueue } = rig;
  const { id } = await api(group + "/goals", {
    token, body: { groupId, objective: "ci-goal-assign" },
  });
  const path = "/api/goals/" + id;
  const post = (action, body = {}) => api(path + "/" + action, { token, body });
  const wait = (ready) => waitForQueue(token, ready, path);
  const issue = (action, memberId) => "!goal-plan " + JSON.stringify({
    plan: "ci-plan-" + action, priority: "high", action,
    memberId, instruction: "ci-worker-" + action,
  }) + "\n[GOAL:DELEGATE]";
  await post("start");
  const count = requests.length;
  const [a, b] = workers;
  replies.push(issue("assign", a), rig.failure, issue("retry", a), rig.failure,
    issue("reassign", b), "[EVIDENCE] ci-worker-output\n[GOAL:MET]", hold);
  await post("advance");
  const review = await wait((g) => waiting() || g.status !== "active" || !g.inFlightRunId);
  assert.ok(waiting(), "BR-185: the manager must inspect the worker result");
  assert.equal(review.status, "active");
  assert.equal(review.work.priority, "high");
  const tasks = review.work.history.filter((h) => h.memberId);
  assert.deepEqual(tasks.map(({ memberId, status }) => [memberId, status]), [
    [a, "failed"], [a, "failed"], [b, "completed"],
  ]);
  assert.equal(new Set(tasks.map((entry) => entry.runId)).size, 3);
  const prompts = requests.slice(count).map(({ body }) => body.messages.at(-1).content);
  assert.equal(prompts.length, 7);
  assert.ok(prompts[0].includes(a) && prompts[0].includes(b));
  for (const [index, action] of [[1, "assign"], [3, "retry"], [5, "reassign"]]) {
    assert.ok(prompts[index].includes("ci-worker-" + action));
  }
  assert.ok(prompts[6].includes("ci-worker-output"));
  takeReply()("[EVIDENCE] ci-reviewed\n[GOAL:MET]");
  const done = await wait((g) => g.status === "awaiting_acceptance");
  assert.deepEqual(done.acceptance.evidence, ["ci-reviewed"]);
  assert.equal((await post("acceptance", {
    goalId: id, decision: "accept", decisionId: done.acceptance.decisionId,
  })).status, "completed");
  assert.deepEqual(replies, []);
  const view = await api(group, { token });
  const rejectInternal = (item) => {
    const raw = JSON.stringify(item);
    assert.ok(!raw.includes("!goal-plan") && !raw.includes("ci-worker-reassign"),
      "private dispatch data escaped the public projection");
  };
  rejectInternal(view);
  rejectInternal(done);
  rejectInternal(await api(group + "/goals", { token }));
  const goalReport = await api("/api/metrics/runs?from=0&to=8640000000000000&by=goal", { token });
  rejectInternal(goalReport);
  assert.ok(goalReport.rows.find(row => row.id === id)?.counts.runs >= tasks.length,
    "BR-334 actual Goal worker attempts must remain attributed after acceptance");
  const assignments = view.delegations.filter(edge => tasks.some(task => task.runId === edge.runId));
  assert.deepEqual(assignments, tasks.map(task => ({
    runId: task.runId, fromMemberId: view.group.adminMemberId, kind: "goal",
  })), "BR-313: each actual Goal worker attempt belongs to the issuing manager");
  const job = view.runs.find((run) => run.id === tasks[2].runId);
  assert.equal(job.agentMemberId, b);
  const result = view.messages.find((message) => message.id === job.outputMessageId);
  assert.ok(result);
  assert.doesNotMatch(result.content, /\[GOAL:MET\]/);
  const parts = async (message, channel) => api(group + "/messages/" + message + "/parts/" + channel, { token });
  for (const message of [job.rootMessageId, job.outputMessageId]) {
    rejectInternal(await parts(message, "final"));
    for (const channel of ["thinking", "artifact"]) {
      assert.equal((await parts(message, channel)).text, "");
    }
  }
  const staged = await api(group + "/goals", {
    token, body: { groupId, objective: "ci-goal-confirm", requireApprovalEachRound: true },
  });
  const next = "/api/goals/" + staged.id;
  const change = (action) => api(next + "/" + action, { token, body: {} });
  const watch = (status) => waitForQueue(token, (goal) => goal.status === status, next);
  const before = requests.length;
  replies.push(issue("assign", a), rig.failure, issue("reassign", b));
  await change("start");
  await change("advance");
  const pending = await watch("awaiting_approval");
  assert.equal(requests.length, before + 3);
  assert.equal(pending.work.history.at(-1).status, "planned");
  await change("approve");
  assert.equal(requests.length, before + 3);
  replies.push("ci-checked-after-approval", "[EVIDENCE] ci-reviewed-after-approval\n[GOAL:MET]");
  await change("advance");
  const approved = await watch("awaiting_acceptance");
  assert.deepEqual(approved.acceptance.evidence, ["ci-reviewed-after-approval"]);
  assert.equal(requests.length, before + 5);
  await change("abort");
  assert.deepEqual(replies, []);
  console.log("Goal assignments OK: plan, failure, retry, reassign, review, human decision");
}

// Use a ChatBot seat, not the CLI test double that shares its HTTP endpoint.
async function checkBotAdvice(rig, token, { manager, transport }) {
  const { api, requests, replies, hold, waiting, takeReply, waitForQueue, tmp } = rig;
  const { id } = await api(group + "/goals", {
    token, body: { groupId, objective: "ci-goal-advice" },
  });
  const path = "/api/goals/" + id;
  const post = (action, body = {}) => api(path + "/" + action, { token, body });
  await post("start");
  const before = requests.length;
  const request = {
    action: "assign", memberId: transport, priority: "high",
    plan: "Collect recommendations", instruction: "ci-suggest-a-plan",
  };
  replies.push("!goal-plan " + JSON.stringify(request) + "\n[GOAL:DELEGATE]",
    "ci-bot-recommendation\n[EVIDENCE] ci-bot-claim\n[GOAL:MET]", hold);
  await post("advance");
  const review = await waitForQueue(token, g => waiting() || g.status !== "active" || !g.inFlightRunId, path);
  assert.equal(review.status, "active");
  assert.ok(waiting() && !review.acceptance, "BR-308: ChatBot cannot submit its own verdict");
  const tasks = review.work.history.filter(h => h.memberId);
  assert.deepEqual(tasks.map(h => [h.memberId, h.status]), [[transport, "completed"]]);
  const state = await api(group, { token });
  assert.equal(state.group.adminMemberId, manager);
  assert.equal(state.members.find(m => m.id === transport)?.kind, "chatbot");
  assert.equal(state.runs.find(r => r.id === review.inFlightRunId)?.agentMemberId, manager);
  assert.equal(requests.length, before + 3);
  const prompt = requests[before + 1].body.messages;
  assert.ok(prompt.at(-1).content.includes(request.instruction));
  assert.ok(!prompt.some(m => m.content.includes(tmp)), "BR-304: private host directory");
  assert.ok(requests[before + 2].body.messages.at(-1).content.includes("ci-bot-recommendation"));
  takeReply()("[EVIDENCE] ci-manager-verification\n[GOAL:MET]");
  const done = await waitForQueue(token, g => g.status === "awaiting_acceptance", path);
  assert.deepEqual(done.acceptance.evidence, ["ci-manager-verification"]);
  assert.equal((await post("acceptance", {
    goalId: id, decision: "accept", decisionId: done.acceptance.decisionId,
  })).status, "completed");
  assert.deepEqual(replies, []);
  console.log("ChatBot advice OK: scoped instruction, independent review and human acceptance");
}
