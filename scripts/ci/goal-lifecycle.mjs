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
  const { id: transport } = await add({
    kind: "chatbot", chatbotProvider: "custom", displayName: "Goal HTTP",
    apiUrl: providerUrl, apiKey: randomBytes(24).toString("hex"), model: "deepseek-v4.1-flash",
  });
  await stop();
  const config = new DatabaseSync(path);
  try {
    const result = config.prepare(`UPDATE agent_profiles SET (adapter,api_url,api_key,model)=(
      SELECT adapter,api_url,api_key,model FROM agent_profiles WHERE member_id=?
        AND adapter='chatbot-custom' AND api_url=? AND model='deepseek-v4.1-flash'
      ) WHERE member_id=? AND adapter='mock'`).run(transport, providerUrl, manager);
    assert.equal(result.changes, 1);
    config.prepare("UPDATE groups SET admin_member_id=? WHERE id=?").run(manager, groupId);
  } finally {
    config.close();
  }
  return restart();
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
  let token = await prepare(rig);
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
  await decide(first, "accept", 400);
  assert.equal((await decide(second, "accept")).status, "completed");
  await decide(second, "accept", 400);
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
  assert.deepEqual(complete.acceptance, second);
  assert.deepEqual(complete.rounds[first.roundIndex].evidence, first.evidence);
  assert.equal(requests.length, total);
  await post("auto-advance", 200, { enabled: false }, other.id);
  await post("start", 200, {}, other.id);
  assert.equal((await post("abort", 200, {}, other.id)).status, "aborted");
  await post("start", 400, {}, other.id);
  console.log("Goals OK: manager, single flight, evidence, user acceptance, replay and cold restart");
}
