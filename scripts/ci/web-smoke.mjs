import assert from "node:assert/strict";
import { createServer } from "node:http";
import { DatabaseSync } from "node:sqlite";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const binary = resolve(process.argv[2]);
const web = resolve(process.argv[3]);
const tmp = await mkdtemp(join(tmpdir(), "panel-smoke-"));
const password = randomBytes(32).toString("hex");
const passwordFile = join(tmp, "bootstrap");
const groupId = "seed-group-ohmyworkpanel";
const group = "/api/groups/" + groupId;
let server, origin, browser;

async function start(bootstrap) {
  const env = {
    ...Object.fromEntries(Object.entries(process.env).filter(([key]) =>
      !key.startsWith("OHMYWORKPANEL_"))),
    NO_PROXY: "*", no_proxy:"*", CURL_HOME: tmp,
    OHMYWORKPANEL_LOOPBACK_ONLY: "1",
    OHMYWORKPANEL_PORT: "0",
    OHMYWORKPANEL_CODEX_PROXY_PORT: "0",
    OHMYWORKPANEL_WEB_DIST: web,
    OHMYWORKPANEL_DATA_DIR: join(tmp, "data"),
  };
  if (bootstrap) env.OHMYWORKPANEL_ADMIN_PASSWORD_FILE = passwordFile;
  server = spawn(binary, [], { cwd: tmp, env, windowsHide: true, stdio: ["ignore", "pipe", "inherit"] });
  await once(server, "spawn");
  const lines = createInterface({ input: server.stdout });
  const timeout = setTimeout(() => server.kill(), 30000);
  try {
    for await (const line of lines) {
      const match = line.match(/^ohMyWorkPanel Web Server -> (http:\/\/127\.0\.0\.1:\d+)$/);
      if (match) return match[1];
    }
    throw Error("Server exited before binding loopback");
  } finally {
    clearTimeout(timeout);
    server.stdout.resume();
  }
}

async function stop() {
  if (server?.pid && server.exitCode === null && server.signalCode === null) {
    const exited = once(server, "exit");
    server.kill();
    await exited;
  }
}

async function api(path, { token, body, status = 200, method = body ? "POST" : "GET" } = {}) {
  const response = await fetch(origin + path, {
    method,
    headers: {
      "Content-Type": "application/json",
      ...(token && { Authorization: "Bearer " + token }),
    },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(10000),
  });
  assert.equal(response.status, status, path + " HTTP " + response.status);
  if (status === 200) return response.json();
}

async function login() {
  assert.equal((await api("/api/health")).ok, true);
  await api(group, { status: 401 });
  await api("/api/auth/login", { body: { username: "root", password: "root" }, status: 401 });
  const auth = await api("/api/auth/login", { body: { username: "root", password } });
  assert.equal(auth.isAdmin, true);
  assert.ok(auth.token);
  return auth.token;
}

async function mockRoundTrip(token) {
  const members = [];
  for (const displayName of ["CI Mock", "CI Mock Two"]) {
    const member = await api(group + "/members", {
      token, body: { groupId, kind: "agent", adapter: "mock", displayName, roleDescription: "CI" },
    });
    assert.ok(member.id);
    members.push(member);
  }
  const [second, first] = members;
  const { runIds, message } = await api("/api/messages", {
    token, body: {
      groupId, senderMemberId: "seed-member-owner-root",
      content: "@CI Mock Two @CI Mock @CI Mock Two hello",
      mentionMemberIds: [first.id, second.id, first.id],
    },
  });
  assert.equal(runIds.length, 2);
  const deadline = performance.now() + 30000;
  while (performance.now() < deadline) {
    const { runs, messages } = await api(group, { token });
    const ordered = runs.filter((r) => r.rootMessageId === message.id);
    assert.deepEqual(ordered.map((r) => r.id), runIds);
    assert.deepEqual(ordered.map((r) => r.agentMemberId), [first.id, second.id]);
    for (const run of ordered) {
      assert.ok(["queued", "running", "completed"].includes(run.status), "Mock run ended in " + run.status);
    }
    const [a, b] = ordered;
    if (a.status !== "completed") assert.equal(b.status, "queued");
    if (b.status === "completed") {
      // Check committed times even if both runs completed between two polls.
      assert.ok(Number.isInteger(a.completedAt) && Number.isInteger(b.startedAt));
      assert.ok(a.completedAt <= b.startedAt, "same-group runs overlapped");
      for (const run of ordered) {
        const reply = messages.find((m) => m.id === run.outputMessageId);
        assert.equal(reply?.status, "completed");
        assert.equal(reply.senderMemberId, run.agentMemberId);
        assert.match(reply.content, /本地模拟 Agent/);
      }
      return { runIds, mockId: second.id, replies: ordered.map((r) => r.outputMessageId) };
    }
    await delay(100);
  }
  throw Error("Mock run timed out");
}

// Fail through the real HTTP adapter on loopback. No API key or provider is needed.
const requests = [];
const repliesForReview = [];
let blocked;
const seen = new Set();
const provider = createServer(async (req, res) => {
  let body = "";
  for await (const chunk of req) body += chunk;
  requests.push({ path: req.url, body: JSON.parse(body) });
  const latest = requests.at(-1).body.messages.at(-1).content;
  const name = ["ci-wait-append", "ci-wait-pause", "ci-wait-stop"].find((key) => latest.includes(key) && !seen.has(key));
  if (name) {
    seen.add(name);
    blocked = { name, response: res, reply: (content) => {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ choices: [{ message: { content } }] }));
    } };
    return;
  }
  res.writeHead(200, { "Content-Type": "application/json" });
  if (repliesForReview.length) {
    res.end(JSON.stringify({ choices: [{ message: { content: repliesForReview.shift() } }] }));
    return;
  }
  const report = requests.length === 2 ? "\n!delivery " + JSON.stringify({
    files: ["src/ci-probe.txt"], diff: "+CI", tests: ["fixture check"], artifacts: ["probe.txt"],
  }) : "";
  res.end(JSON.stringify(requests.length === 1
    ? { error: { message: "ci-failed-once" } }
    : { choices: [{ message: { content: "CI retry succeeded" + report } }],
        usage: { prompt_tokens: 31, completion_tokens: 9, total_tokens: 40 } }));
});

async function waitForQueue(token, ready, path = group) {
  const deadline = performance.now() + 30000;
  while (performance.now() < deadline) {
    const state = await api(path, { token });
    if (ready(state)) return state;
    await delay(100);
  }
  throw Error("Timed out waiting for queue state");
}

async function pauseAndPost(token, mockId) {
  provider.listen(0, "127.0.0.1");
  await once(provider, "listening");
  const bot = await api(group + "/members", {
    token, body: {
      groupId, kind: "chatbot", chatbotProvider: "custom", displayName: "CI Offline", roleDescription: "CI",
      apiUrl: "http://127.0.0.1:" + provider.address().port + "/v1",
      apiKey: randomBytes(24).toString("hex"), model: "deepseek-v4.1-flash",
    },
  });
  const post = (content, mentionMemberIds) => api("/api/messages", {
    token, body: { groupId, senderMemberId: "seed-member-owner-root", content, mentionMemberIds },
  });
  const { runIds: [failure, waiting] } = await post("@CI Offline @CI Mock fail once", [bot.id, mockId]);
  const state = await waitForQueue(token, ({ runs }) => runs.find((run) => run.id === failure)?.status === "failed");
  assert.equal(requests.length, 1);
  assert.equal(state.queue.pending[0]?.runId, failure);
  assert.deepEqual(state.queue.waiting.map((item) => item.runId), [waiting]);
  const { runIds: [jump] } = await post("@CI Mock urgent", [mockId]);
  return { failure, waiting, jump, botId: bot.id };
}

async function runControls(token, botId) {
  const send = async (name) => {
    const { runIds: [id], message } = await api("/api/messages", {
      token, body: { groupId, senderMemberId: "seed-member-owner-root", content: name, mentionMemberIds: [botId] },
    });
    await waitForQueue(token, ({ queue }) => queue.running?.runId === id && blocked?.name === name);
    return { id, message };
  };
  const act = (action, runId, extra = {}) => api(group + "/queue", {
    token, body: { groupId, action, runId, ...extra },
  });
  // Hold the HTTP reply until the operation has committed, with no timing race.
  const first = await send("ci-wait-append");
  await act("append", first.id, { instruction: "ci-next-input" });
  assert.deepEqual((await api(group, { token })).queue.running.appended, ["ci-next-input"]);
  blocked.reply("ci-first-output");
  const after = await waitForQueue(token, ({ runs }) =>
    runs.filter((r) => r.rootMessageId === first.message.id && r.status === "completed").length === 2);
  assert.equal(after.runs.filter((r) => r.rootMessageId === first.message.id).length, 2);
  assert.deepEqual(after.queue.appendHistory[first.id], ["ci-next-input"]);
  const prompt = requests.at(-1).body.messages.at(-1).content;
  for (const part of ["ci-wait-append", "ci-next-input", "ci-first-output"]) assert.ok(prompt.includes(part));

  for (const action of ["pause", "stop"]) {
    const current = await send("ci-wait-" + action);
    const closed = once(blocked.response, "close", { signal: AbortSignal.timeout(10000) });
    if (action === "pause") await act(action, current.id);
    else await api("/api/runs/" + current.id + "/cancel", { token, body: {} });
    await closed;
    const state = await api(group, { token });
    assert.equal(state.queue.pending[0]?.runId, current.id);
    const status = state.runs.find((r) => r.id === current.id)?.status;
    assert.equal(status, action === "pause" ? "interrupted" : "cancelled");
    if (action === "pause") {
      assert.ok(state.queue.pending[0].resumable);
      const next = await act("resume", current.id);
      assert.notEqual(next, current.id);
      const result = await waitForQueue(token, ({ runs }) => runs.some((r) => r.id === next && r.status === "completed"));
      assert.equal(result.runs.find((r) => r.id === current.id).status, "interrupted");
      assert.match(requests.at(-1).body.messages.at(-1).content, /ci-wait-pause/);
    } else await act("skip", current.id);
  }
  assert.equal(requests.length, 7);
  assert.ok(requests.every((r) => r.body.model === "deepseek-v4.1-flash"));
  console.log("Run controls OK: append, follow-up, pause and resume, stop, HTTP disconnect");
}

async function resumeQueue(token, { failure, waiting, jump }) {
  const change = (action, runId, extra = {}) => api(group + "/queue", {
    token, body: { groupId, action, runId, ...extra },
  });
  const initial = await api(group, { token });
  assert.deepEqual(initial.queue.pending.map((i) => i.runId), [failure]);
  assert.deepEqual(initial.queue.waiting.map((i) => i.runId), [waiting, jump]);
  await change("jump", jump);
  const done = await waitForQueue(token, ({ runs }) => runs.find((run) => run.id === jump)?.status === "completed");
  assert.deepEqual(done.queue.pending.map((i) => i.runId), [failure]);
  assert.equal(done.runs.find((r) => r.id === waiting).status, "queued");
  assert.equal(requests.length, 1);
  const retry = await change("retry", failure, { instruction: "verify-ci-retry" });
  const released = await waitForQueue(token, ({ runs }) => runs.find((r) => r.id === waiting)?.status === "completed");
  assert.deepEqual(released.queue.pending, []);
  const attempt = released.runs.find((r) => r.id === retry);
  assert.equal(attempt?.status, "completed");
  assert.ok(attempt.completedAt <= released.runs.find((r) => r.id === waiting).startedAt);
  assert.equal(released.runs.find((r) => r.id === failure).status, "failed");
  assert.equal(requests.length, 2);
  assert.ok(requests.every((r) => r.path === "/v1/chat/completions" && r.body.model === "deepseek-v4.1-flash"));
  assert.match(requests[1].body.messages.at(-1).content, /verify-ci-retry/);
  assert.equal(released.messages.find((m) => m.id === attempt.outputMessageId).content, "CI retry succeeded");
  return { failure, retry };
}

async function checkDelivery(token, {failure, retry}) {
  const get = (id) => api("/api/runs/" + id + "/delivery", { token });
  const delivery = await get(retry);
  assert.equal(delivery.runId, retry);
  assert.ok(Number.isSafeInteger(delivery.elapsedMs) && delivery.elapsedMs >= 0);
  assert.equal(delivery.adapter.tokens, 40);
  assert.equal(delivery.reported.tokens, null);
  assert.deepEqual(delivery.adapter.files, []);
  assert.deepEqual(delivery.reported.files, ["src/ci-probe.txt"]);
  assert.equal(delivery.reported.diff, "+CI");
  assert.deepEqual(delivery.reported.tests, ["fixture check"]);
  assert.deepEqual(delivery.reported.artifacts, ["probe.txt"]);
  const original = await get(failure);
  assert.equal(original.adapter.tokens, null);
  assert.deepEqual(original.reported.files, []);
  console.log("Delivery OK: provider usage isolated by run and separate from the Agent report");
}

// No installed CLI or Runner is needed. Seed a separate project in our
// stopped, temporary server. Never grant editing rights on the system group.
function seedRuleProject() {
  const db = new DatabaseSync(join(tmp, "data", "ohmyworkpanel.sqlite3"));
  try {
    db.prepare(`INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
      VALUES('ci-project','CI project',?,'ci-owner',1,'project')`).run(tmp);
    db.prepare(`INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
      VALUES('ci-owner','ci-project','user','Owner','','',1,'seed-user-root')`).run();
  } finally {
    db.close();
  }
}

async function checkRules(token) {
  const groupId = "ci-project";
  const group = "/api/groups/" + groupId;
  const wait = (ready) => waitForQueue(token, ready, group);
  const { id: botId } = await api(group + "/members", {
    token, body: {
      groupId, kind: "chatbot", chatbotProvider: "custom", displayName: "Rule Test", roleDescription: "CI",
      apiUrl: "http://127.0.0.1:" + provider.address().port + "/v1",
      apiKey: randomBytes(24).toString("hex"), model: "deepseek-v4.1-flash",
    },
  });
  const rules = group + "/rules";
  const before = await api(rules, { token });
  assert.equal(before.canEdit, true, "workspace creator must be able to set project rules");
  const config = {
    groupId, announcement: "ci-pinned-rule", conflictKeywords: ["ci-restricted"],
    reviewRules: [{ mode: "all", reviewerMemberId: botId }],
  };
  const saved = await api(rules, { token, body: config });
  assert.deepEqual(saved.conflictKeywords, config.conflictKeywords);
  assert.equal((await api(rules, { token })).reviewRules[0].reviewerMemberId, botId);
  const post = () => api("/api/messages", {
    token, body: {
      groupId, senderMemberId: "ci-owner",
      content: "CI-RESTRICTED", mentionMemberIds: [botId],
    },
  });
  const count = requests.length;
  const { runIds: [denied] } = await post();
  const paused = await wait(({ queue }) => queue.pending[0]?.runId === denied);
  assert.deepEqual(paused.queue.pending[0].conflictKeywords, ["ci-restricted"]);
  assert.ok(!paused.runs.find((r) => r.id === denied).outputMessageId);
  assert.equal(requests.length, count);
  const change = (action, runId, extra = {}) => api(group + "/queue", {
    token, body: { groupId, action, runId, ...extra },
  });
  const revised = await change("revise_conflict", denied, { instruction: "ci-safe" });
  const review = async (id) => {
    const waiting = await wait(({ runs }) => runs.find((r) => r.id === id)?.status === "awaiting_review");
    const task = waiting.runs.find((r) => r.id === id);
    assert.match(task.errorMessage, /相同.*人工/);
    assert.ok(!task.reviewerMemberId && !waiting.runs.some((r) => r.parentRunId === id));
    await api("/api/runs/" + id + "/review", { token, body: { decision: "approved" } });
    const done = (await api(group, { token })).runs.find((r) => r.id === id);
    assert.equal(done.reviewStatus, "approved");
    assert.ok(!done.errorMessage);
  };
  await review(revised);
  assert.match(requests.at(-1).body.messages.at(-1).content, /ci-safe/);
  assert.match(requests.at(-1).body.messages[0].content, /ci-pinned-rule/);
  const { runIds: [second] } = await post();
  await wait(({ queue }) => queue.pending[0]?.runId === second);
  await review(await change("allow_conflict", second));
  const { runIds: [third] } = await post();
  await wait(({ queue }) => queue.pending[0]?.runId === third);
  await change("cancel_conflict", third);
  assert.equal(requests.length, count + 2);
  console.log("Rules OK: paused before execution, revision, once-only approval, manual review and cancellation");
  return botId;
}

// The fixture uses a real project member with a loopback HTTP transport
// for the administrator's decisions. No CLI credentials or internet access.
async function checkRework(token, executor) {
  const groupId = "ci-project";
  const group = "/api/groups/" + groupId;
  const add = (displayName) => api(group + "/members", {
    token, body: { groupId, kind: "agent", adapter: "mock", displayName, roleDescription: "CI" },
  });
  const { id: reviewer } = await add("CI Reviewer");
  const { id: manager } = await add("CI Manager");
  await stop();
  const db = new DatabaseSync(join(tmp, "data", "ohmyworkpanel.sqlite3"));
  try {
    // Replace only the two mock transports in this disposable fixture.
    const info = db.prepare(`UPDATE agent_profiles SET (adapter,api_url,api_key,model)=(
      SELECT adapter,api_url,api_key,model FROM agent_profiles WHERE member_id=?
        AND adapter='chatbot-custom' AND api_url=? AND model='deepseek-v4.1-flash'
      ) WHERE member_id IN (?,?) AND adapter='mock'`)
      .run(executor, "http://127.0.0.1:" + provider.address().port + "/v1", reviewer, manager);
    assert.equal(info.changes, 2);
    db.prepare("UPDATE groups SET admin_member_id=? WHERE id=?").run(manager, groupId);
  } finally {
    db.close();
  }
  origin = await start(false);
  token = await login();
  const post = async (content) => (await api("/api/messages", {
    token, body: { groupId, senderMemberId: "ci-owner", content, mentionMemberIds: [executor] },
  })).runIds[0];
  const rule = {
    groupId, announcement: "ci-independent-review", conflictKeywords: [],
    reviewRules: [{ mode: "agent", agentMemberId: executor, reviewerMemberId: reviewer }],
  };
  await api(group + "/rules", { token, body: rule });
  const count = requests.length;
  const wait = (ready) => waitForQueue(token, ready, group);
  repliesForReview.push("original ci-evidence", "CHANGES_REQUESTED: missing ci-check",
    '!rework {"action":"rework","feedback":"add ci-regression"}', "ci-evidence corrected", "APPROVED");
  const initial = await post("ci-rework-task");
  const completed = await wait(({ runs, reworks }) =>
    runs.some((r) => reworks?.[r.id]?.originalRunId === initial && r.reviewStatus === "approved"));
  const chain = completed.runs.slice(completed.runs.findIndex((r) => r.id === initial));
  assert.deepEqual(chain.map((r) => r.agentMemberId), [executor, reviewer, manager, executor, reviewer]);
  assert.equal(chain[0].status, "changes_requested");
  assert.equal(chain[3].status, "completed");
  assert.equal(completed.reworks[chain[2].id].decision, true);
  const item = completed.reworks[chain[3].id];
  assert.equal(item.round, 1);
  assert.equal(item.requesterMemberId, "ci-owner");
  assert.match(item.feedback, /ci-regression/);
  assert.equal(requests.length, count + 5);
  const messages = (offset) => requests[count + offset].body.messages;
  assert.match(messages(2)[0].content, /!rework/);
  assert.match(messages(2)[0].content, /missing ci-check/);
  for (const text of ["ci-rework-task", "ci-evidence", "missing ci-check", "add ci-regression"]) {
    assert.ok(messages(3).at(-1).content.includes(text), text);
  }
  assert.equal(repliesForReview.length, 0);
  assert.ok(!completed.messages.some((m) => m.content.includes("!rework")));
  repliesForReview.push("needs a decision", "NOT APPROVED");
  const undecided = await post("ci-human");
  const manual = await wait(({ runs }) => runs.some((r) => r.id === undecided && r.errorMessage?.includes("人工")));
  assert.equal(manual.runs.find((r) => r.id === undecided).reviewStatus, "pending");
  assert.equal(requests.length, count + 7);
  await api("/api/runs/" + undecided + "/review", { token, body: { decision: "rejected" } });
  await stop();
  origin = await start(false);
  const saved = await api(group, { token: await login() });
  assert.equal(saved.runs.find((r) => r.id === undecided).status, "changes_requested");
  assert.deepEqual(saved.reworks[chain[3].id], item);
  console.log("Rework OK: independent review, administrator decision, linked correction, re-review and manual fallback");
}

async function checkProjectVersions(executor) {
  const groupId = "ci-project";
  const group = "/api/groups/" + groupId;
  const endpoint = "/api/project-versions";
  let token = await login();
  const board = () => api(group + "/version-board", { token });
  const initial = await board();
  assert.equal(initial.canManage, true);
  assert.equal(initial.versions.length, 1);
  const [first] = initial.versions;
  assert.equal(first.name, "v0.1.0");
  assert.equal(first.status, "planning");
  assert.equal(first.gitSha, null);
  assert.equal(initial.activeVersionId, first.id);
  // The real administrator transport uses the in-process loopback provider.
  repliesForReview.push('ci-next-delivery\n!version {"name":"v0.2.0","reason":"ci-next-feature"}');
  const { runIds: [advice] } = await api("/api/messages", {
    token, body: { groupId, senderMemberId: "ci-owner", content: "ci-propose", mentionMemberIds: [initial.adminMemberId] },
  });
  const before = await waitForQueue(token, ({ runs }) => runs.some((r) => r.id === advice && r.status === "completed"), group);
  assert.ok(!before.messages.some((m) => m.content.includes("!version ")));
  const suggestion = { versionId: first.id, runId: advice, name: "v0.2.0", reason: "ci-next-feature" };
  assert.deepEqual((await board()).nextSuggestion, suggestion);
  const adopt = (status) => api(group + "/version-suggestions/" + advice + "/accept", { token, status, body: {} });
  await adopt(400);
  const git = endpoint + "/" + first.id + "/git";
  await api(git + "/preview", { token, status: 400, body: { kind: "branch", value: "main" } });
  await api(git, { token, status: 422, body: {} });
  await api(git, { token, status: 400, body: { binding: {
    kind: "branch", value: "main", sha: "a".repeat(40), previewId: "unconfirmed",
  } } });
  assert.deepEqual((await board()).gitBindings, {});
  assert.ok(before.runs.length >= 5);
  for (const run of before.runs) assert.equal(before.versionBindings[run.id], first.id);
  const create = (status) => api(endpoint, {
    token, status, body: { groupId, name: "v0.2.0", requesterMemberId: "ci-owner" },
  });
  await create(400);
  const release = (status) => api(endpoint + "/" + first.id + "/release", { token, status, body: {} });
  await release(400);
  await api(endpoint + "/" + first.id + "/ask", { token, status: 403, body: { senderMemberId: executor } });
  assert.equal((await board()).versions[0].status, "planning");

  // Model a project that has already passed acceptance. The acceptance transition belongs to B18.
  await stop();
  const db = new DatabaseSync(join(tmp, "data", "ohmyworkpanel.sqlite3"));
  try {
    const update = db.prepare("UPDATE project_versions SET status='awaiting_release' WHERE id=? AND group_id=?");
    assert.equal(update.run(first.id, groupId).changes, 1);
  } finally {
    db.close();
  }
  origin = await start(false);
  token = await login();
  assert.equal((await release(200)).status, "released");
  await release(400);
  await stop();
  origin = await start(false);
  token = await login();
  const empty = await board();
  assert.equal(empty.activeVersionId ?? null, null);
  assert.equal(empty.versions.length, 1);
  const count = requests.length;
  const body = { groupId, senderMemberId: "ci-owner", content: "ci-version-fix", mentionMemberIds: [executor] };
  await api("/api/messages", { token, status: 400, body });
  const blocked = await api(group, { token });
  assert.ok(!blocked.messages.some((message) => message.content === body.content));
  assert.equal(blocked.runs.length, before.runs.length);
  assert.equal(requests.length, count);

  assert.deepEqual(empty.nextSuggestion, suggestion);
  const next = await adopt(200);
  assert.equal(next.name, suggestion.name);
  assert.equal(next.oneLiner, suggestion.reason);
  assert.equal(next.requesterMemberId, "ci-owner");
  await adopt(400);
  assert.equal((await board()).nextSuggestion, null);
  assert.equal(requests.length, count);
  assert.notEqual(next.id, first.id);
  assert.equal((await board()).activeVersionId, next.id);
  const { runIds: [id] } = await api("/api/messages", { token, body: { ...body, mentionMemberIds: [initial.adminMemberId] } });
  const saved = await waitForQueue(token, ({ runs }) => runs.some((r) => r.id === id && r.status === "completed"), group);
  assert.equal(saved.versionBindings[id], next.id);
  for (const run of before.runs) assert.equal(saved.versionBindings[run.id], first.id);
  console.log("Versions OK: one initial version, inherited review history, release lock, restart, explicit suggestion adoption and Git scope");
}

async function checkClarification() {
  const groupId = "ci-project";
  const group = "/api/groups/" + groupId;
  const senderMemberId = "ci-owner";
  let token = await login();
  const loadBoard = () => api(group + "/version-board", { token });
  const before = await loadBoard();
  const version = before.activeVersionId;
  const endpoint = "/api/project-versions/" + version;
  const play = (status) => api(endpoint + "/play", { token, status, body: { senderMemberId } });
  const approve = (status) => api(endpoint + "/waves/approve", {
    token, status, body: { waves: [{ title: "ci-review-scope" }] },
  });
  const send = async (content, reply) => {
    repliesForReview.push(reply);
    const { runIds: [id] } = await api("/api/messages", {
      token, body: { groupId, senderMemberId, content, mentionMemberIds: [] },
    });
    assert.ok(id, "Manager must handle the requester’s clarification");
    const state = await waitForQueue(token, ({ runs }) => runs.some((r) => r.id === id && r.status === "completed"), group);
    const message = state.messages.find((m) => m.parentRunId === id);
    assert.ok(message && !/!(ask|roadmap) /.test(message.content));
    assert.equal(state.versionBindings[id], version);
    return id;
  };
  const count = requests.length;
  const first = await send("ci-scope-request", '请确认平台\n!ask {"question":"ci-which-platform?"}');
  const opened = await loadBoard();
  assert.equal(opened.askingVersionId, version);
  assert.equal(opened.clarification.requesterMemberId, senderMemberId);
  assert.equal(opened.clarification.turns[0].runId, first);
  await approve(400);
  await play(400);
  await stop();
  origin = await start(false);
  token = await login();
  assert.deepEqual((await loadBoard()).clarification, opened.clarification);
  await send("ci-linux-and-windows", '请确认网络条件\n!ask {"question":"ci-which-network?"}');
  const draft = { what: "ci-draft-scope", who: "ci-owner", how: "ci-mock", oneLiner: "ci-plan" };
  const last = await send("ci-offline", "路线图可供审阅\n!roadmap " + JSON.stringify(draft));
  const messages = requests.at(-1).body.messages;
  assert.deepEqual(messages.map((m) => m.role), ["system", "user"]);
  const seenByManager = messages.at(-1).content;
  for (const text of ["ci-scope-request", "ci-which-platform?", "ci-linux-and-windows", "ci-which-network?", "ci-offline"]) {
    assert.ok(seenByManager.includes(text), text);
  }
  const proposed = await loadBoard();
  assert.deepEqual(proposed.clarification.draft, { runId: last, ...draft });
  assert.equal(proposed.clarification.turns.length, 2);
  assert.notEqual(proposed.versions.find((v) => v.id === version).what, draft.what);
  await approve(400);
  const save = (status, body) => api(endpoint + "/roadmap", { token, method: "PUT", status, body });
  await save(400, { ...draft, reviewedDraftRunId: first });
  const saved = await save(200, { ...draft, what: "ci-user-edited", reviewedDraftRunId: last });
  assert.equal(saved.what, "ci-user-edited");
  assert.equal(saved.status, "planning");
  await play(400);
  const approved = await approve(200);
  assert.equal(approved.version.status, "ready");
  await approve(400);
  const modified = await save(200, { how: "ci-later-change" });
  assert.equal(modified.status, "ready");
  assert.equal((await loadBoard()).waves.find((w) => w.versionId === version).id, approved.waves[0].id);
  assert.equal(requests.length, count + 3);
  const { runId } = await play(200);
  const done = await waitForQueue(token, ({ runs }) => runs.some((r) => r.id === runId && r.status === "completed"), group);
  assert.equal(done.versionBindings[runId], version);
  assert.ok(JSON.stringify(requests.at(-1).body.messages).includes("ci-later-change"));
  console.log("Ask OK: scoped conversation, restart, reviewable draft, explicit approval and separate execution");
}

try {
  await writeFile(passwordFile, password, { mode: 0o600 });
  origin = await start(true);
  const token = await login();
  const { runIds, mockId, replies } = await mockRoundTrip(token);
  const held = await pauseAndPost(token, mockId);
  await stop();
  await rm(passwordFile);
  origin = await start(false);
  const restarted = await login();
  const saved = await api(group, { token: restarted });
  assert.deepEqual(saved.runs.filter((r) => runIds.includes(r.id)).map((r) => r.id), runIds);
  const missing = saved.handoffs?.find((card) => card.sourceMessageId === replies[0]);
  assert.equal(missing?.status, "missing", "mock provides no explicit A2A handoff");
  assert.equal(missing.targetMemberId, saved.runs.find((r) => r.id === runIds[1]).agentMemberId);
  assert.equal(missing.fields, undefined);
  for (const reply of replies) {
    assert.ok(saved.messages.some((m) => m.id === reply && m.status === "completed"));
  }

  browser = await chromium.launch({ headless: true });
  const page = await browser.newPage();
  const errors = [];
  const assets = new Set();
  page.on("pageerror", (e) => errors.push(e.name));
  page.on("response", (response) => {
    const type = response.request().resourceType();
    if (["script", "stylesheet"].includes(type)) {
      if (!response.ok()) errors.push(type);
      assets.add(type);
    }
  });
  const index = await page.goto(origin);
  assert.equal(index.status(), 200);
  const html = await index.text();
  assert.match(html, /id="root"/);
  const paths = [...html.matchAll(/(?:src|href)="(\/assets\/[^"]+\.(?:js|css))"/g)];
  assert.ok(paths.length > 0);
  for (const [, path] of paths) {
    const asset = await page.request.get(origin + path);
    assert.equal(asset.status(), 200);
    assert.match(asset.headers()["content-type"], path.endsWith(".js") ? /javascript/ : /text\/css/);
  }
  await page.locator('.auth-form input[autocomplete="username"]').fill("root");
  await page.locator('.auth-form input[type="password"]').fill(password);
  await page.locator('.auth-form button[type="submit"]').click();
  await page.locator(".pv-root #app #content").first().waitFor();
  await page.getByText(/本地模拟 Agent/).first().waitFor();
  await page.getByRole("group", { name: "交接卡片" }).filter({ hasText: "未交接" }).first().waitFor();
  const result = await resumeQueue(restarted, held);
  console.log("Queue OK: pause, restart, manual jump, retain failure, retry with instructions, continue");
  await checkDelivery(restarted, result);
  const reportMessage = page.locator("article.message").filter({ hasText: "CI retry succeeded" });
  await reportMessage.getByRole("button", {name: "交付结果", exact: true}).click();
  const reportCard = reportMessage.getByRole("region", {name: "交付结果", exact: true});
  await reportCard.getByText("src/ci-probe.txt", {exact: true}).waitFor();
  await reportCard.getByText("40", {exact: true}).waitFor();
  assert.doesNotMatch(await reportMessage.locator(".bubble").innerText(), /!delivery/);
  await reportMessage.getByRole("button", {name: "收起交付结果", exact: true}).click();
  await runControls(restarted, held.botId);
  assert.deepEqual(errors, []);
  assert.ok(assets.has("script") && assets.has("stylesheet"));
  await browser.close();
  browser = null;
  await stop();
  seedRuleProject();
  origin = await start(false);
  const afterRestart = await login();
  await checkDelivery(afterRestart, result);
  const executor = await checkRules(afterRestart);
  await checkRework(afterRestart, executor);
  await checkProjectVersions(executor);
  await checkClarification();
  console.log("Web smoke OK: auth, ordered mock runs, persisted replies, browser login and chat");
} finally {
  try {
    provider.close();
    provider.closeAllConnections();
    await browser?.close();
  } finally {
    await stop();
    await rm(tmp, { recursive: true, force: true });
  }
}
