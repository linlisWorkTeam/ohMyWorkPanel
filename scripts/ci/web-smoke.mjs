import assert from "node:assert/strict";
import { Buffer } from "node:buffer";
import console from "node:console";
import { performance } from "node:perf_hooks";
import process from "node:process";
import { clearTimeout, setTimeout } from "node:timers";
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
import { scriptedServer } from "./scripted-server.mjs";
import { checkGoals } from "./goal-lifecycle.mjs";
import { checkCollaboration } from "./group-collaboration.mjs";

const { fetch, AbortSignal } = globalThis;
const binary = resolve(process.argv[2]);
const web = resolve(process.argv[3]);
const tmp = await mkdtemp(join(tmpdir(), "panel-smoke-"));
const password = randomBytes(32).toString("hex");
const passwordFile = join(tmp, "bootstrap");
const groupId = "seed-group-ohmyworkpanel";
const group = "/api/groups/" + groupId;
let server, origin, browser, scripted;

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
  const options = { cwd: tmp, env, windowsHide: true, stdio: ["ignore", "pipe", "inherit"] };
  if (scripted) env.OHMYWORKPANEL_TEST_PROVIDER = String(provider.address().port);
  server = scripted ? spawn(scripted, ["--exact", "web::fixture_server::loopback", "--nocapture"], options)
    : spawn(binary, [], options);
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
const failAssignment = Symbol("fail one goal assignment");
const holdCollaboration = Symbol("hold a collaboration decision");
let blocked;
const seen = new Set();
const provider = createServer(async (req, res) => {
  let body = "";
  req.setEncoding("utf8");
  for await (const chunk of req) body += chunk;
  requests.push({ path: req.url, body: JSON.parse(body) });
  const latest = requests.at(-1).body.messages.at(-1).content;
  const name = ["ci-wait-append", "ci-wait-pause", "ci-wait-stop", "ci-wait-wave"].find((key) => latest.includes(key) && !seen.has(key));
  if (name) {
    seen.add(name);
    blocked = { name, response: res, reply: (content) => {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ choices: [{ message: { content } }] }));
    } };
    return;
  }
  res.writeHead(200, { "Content-Type": "application/json" });
  if (repliesForReview[0] === failAssignment) {
    repliesForReview.shift();
    res.end(JSON.stringify({ error: { message: "ci-assignment-error" } }));
    return;
  }
  if (repliesForReview[0] === holdCollaboration) {
    repliesForReview.shift();
    blocked = { name: "ci-a2a", response: res, reply: (content) => {
      res.end(JSON.stringify({ choices: [{ message: { content } }] }));
    } };
    return;
  }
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
    const info = db.prepare(`UPDATE agent_profiles SET (api_url,api_key,model)=(
      SELECT api_url,api_key,model FROM agent_profiles WHERE member_id=?
        AND adapter='chatbot-custom' AND api_url=? AND model='deepseek-v4.1-flash'
      ) WHERE member_id IN (?,?) AND adapter='mock'`)
      .run(executor, "http://127.0.0.1:" + provider.address().port + "/v1", reviewer, manager);
    assert.equal(info.changes, 2);
    db.prepare("UPDATE groups SET admin_member_id=? WHERE id=?").run(manager, groupId);
    scripted = scriptedServer();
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
  return reviewer;
}

function passPrecheck() {
  return 'ci-version-reviewed\n!precheck {"decision":"pass","reason":"ci-ready","issues":[],"risks":["ci-only"]}';
}

async function waitForAcceptance(board, id, previous) {
  const deadline = performance.now() + 30000;
  while (performance.now() < deadline) {
    const item = (await board()).acceptance.find((r) => r.versionId === id);
    if (item && item.reportId !== previous && item.status !== "checking") {
      assert.equal(item.status, "pending", item.reason);
      assert.deepEqual(item.risks, ["ci-only"]);
      return item;
    }
    await delay(100);
  }
  throw Error("Timed out waiting for the administrator’s precheck");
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

  // Previous versions could be waiting for release without an acceptance
  // report. Such a database must now pass the same two decisions.
  await stop();
  // Simulate a version previously linked on desktop. This service has no
  // authorized Runner. Local Git must stay inaccessible even to a manager.
  const priorBinding = {kind: "branch", value: "main", sha: "b".repeat(40)};
  const db = new DatabaseSync(join(tmp, "data", "ohmyworkpanel.sqlite3"));
  try {
    const update = db.prepare("UPDATE project_versions SET status='awaiting_release' WHERE id=? AND group_id=?");
    assert.equal(update.run(first.id, groupId).changes, 1);
    db.prepare("UPDATE project_versions SET kind='branch',git_sha=? WHERE id=?").run(priorBinding.sha, first.id);
    db.prepare("INSERT INTO app_settings(key,value) VALUES(?,?)").run(
      "version.git.bound." + Buffer.byteLength(groupId) + "." + groupId + "." + first.id,
      JSON.stringify([groupId, first.id, priorBinding]),
    );
  } finally {
    db.close();
  }
  origin = await start(false);
  token = await login();
  await release(400);
  const accept = (body, status = 200) => api(endpoint + "/" + first.id + "/acceptance",
    { token, status, body: { senderMemberId: "ci-owner", ...body } });
  await accept({ action: "recheck", senderMemberId: executor }, 403);
  await accept({ action: "approve", reportId: "forged" }, 400);
  repliesForReview.push(passPrecheck());
  await accept({ action: "recheck" });
  const { reportId } = await waitForAcceptance(board, first.id);
  await release(400);
  const approved = await accept({ action: "approve", reportId });
  assert.equal(approved.status, "approved");
  assert.equal((await board()).versions[0].status, "awaiting_release");
  const total = (await api(group, { token })).runs.length;
  assert.ok(total > before.runs.length);
  const publication = endpoint + "/" + first.id + "/git-release";
  const preview = (mode, status) => api(publication + "/preview", { token, status, body: { mode } });
  const confirm = (previewId, status) => api(publication + "/confirm", { token, status, body: { previewId } });
  assert.deepEqual((await board()).gitBindings[first.id], priorBinding);
  await release(400);
  await preview("push", 400);
  await preview("commit", 400);
  await preview("workspace", 400);
  await api(publication + "/preview", {
    token, status: 422,
    body: { mode: "workspace", snapshotRef: "refs/heads/main", workspacePath: tmp },
  });
  assert.equal((await board()).versions[0].status, "awaiting_release");
  const publicationPreview = await preview("panel", 200);
  assert.equal(publicationPreview.mode, "panel");
  assert.equal(publicationPreview.snapshotRef ?? null, null);
  assert.deepEqual(publicationPreview.files, []);
  await confirm("forged", 400);
  assert.equal((await confirm(publicationPreview.previewId, 200)).status, "released");
  await confirm(publicationPreview.previewId, 400);
  const receipt = (await board()).gitReleases[first.id];
  assert.equal(receipt.status, "released");
  assert.equal(receipt.mode, "panel");
  assert.equal(receipt.snapshotRef ?? null, null);
  assert.equal(receipt.commit, null);
  console.log("Git release OK: no host fallback, deliberate panel-only choice, single confirmation");
  await release(400);
  await stop();
  origin = await start(false);
  token = await login();
  const empty = await board();
  assert.equal(empty.activeVersionId ?? null, null);
  assert.equal(empty.versions.length, 1);
  assert.deepEqual(empty.gitReleases[first.id], receipt);
  const count = requests.length;
  const body = { groupId, senderMemberId: "ci-owner", content: "ci-version-fix", mentionMemberIds: [executor] };
  await api("/api/messages", { token, status: 400, body });
  const blocked = await api(group, { token });
  assert.ok(!blocked.messages.some((message) => message.content === body.content));
  assert.equal(blocked.runs.length, total);
  assert.equal(requests.length, count);

  const waiting = group + "/waiting-requests";
  const list = () => api(waiting, { token });
  const input = { senderMemberId: body.senderMemberId, content: body.content, mentionMemberIds: [initial.adminMemberId] };
  const hold = (data) => api(waiting, { token, body: data });
  const discard = await hold({ ...input, content: "ci-discard" });
  await api(waiting + "/" + discard.id, { token, method: "DELETE" });
  assert.deepEqual(await list(), []);
  await api(waiting, { token, status: 403, body: { ...input, senderMemberId: executor } });
  const draft = await hold(input);
  assert.equal((await hold(input)).id, draft.id);
  const sendHeld = (versionId, status) => api(waiting + "/" + draft.id + "/send", { token, status, body: { versionId } });
  await sendHeld(first.id, 400);
  await stop();
  origin = await start(false);
  token = await login();
  assert.deepEqual(await list(), [draft]);
  assert.equal((await api(group, { token })).messages.length, blocked.messages.length);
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
  const inheritance = (await board()).inheritances.find((info) => info.versionId === next.id);
  assert.equal(inheritance.sourceVersionId, first.id);
  assert.equal(inheritance.sourceName, first.name);
  assert.ok(inheritance.openIssues.includes("ci-only"));
  assert.ok(inheritance.nextSteps.includes(suggestion.reason));
  assert.deepEqual(await list(), [draft]);
  await sendHeld(first.id, 400);
  assert.deepEqual(await list(), [draft]);
  assert.equal(requests.length, count);
  const agentGit = group + "/git-actions";
  const actions = () => api(agentGit, { token });
  assert.deepEqual(await actions(), { canManage: true, items: [] });
  await api(agentGit + "/missing", { token, status: 422, body: { decision: "retry", groupId } });
  await api(agentGit + "/missing", { token, status: 404, body: { decision: "skip" } });
  await api(agentGit + "/missing", { token, status: 422, body: { decision: "approve", target: "other" } });
  for (const decision of ["approve", "reject"]) {
    await api(agentGit + "/missing", { token, status: 404, body: { decision } });
  }
  // This manager uses the loopback ChatBot transport. Neither the manager
  // identity nor a familiar Git protocol line confers CLI permissions.
  repliesForReview.push('!git {"action":"branch","name":"ci-bot-must-not-write"}');
  const { runIds: [id] } = await sendHeld(next.id, 200);
  await sendHeld(next.id, 404);
  assert.deepEqual(await list(), []);
  const saved = await waitForQueue(token, ({ runs }) => runs.some((r) => r.id === id && r.status === "completed"), group);
  assert.equal(saved.versionBindings[id], next.id);
  assert.equal(saved.messages.filter((m) => m.content === input.content).length, 1);
  assert.equal(requests.length, count + 1);
  assert.deepEqual(await actions(), { canManage: true, items: [] });
  repliesForReview.push('!git {"action":"push","target":"ci-bot-must-not-push"}');
  const { runIds: [pushId] } = await api("/api/messages", {
    token, body: { ...body, content: "ci-bot-approval", mentionMemberIds: [initial.adminMemberId] },
  });
  await waitForQueue(token, ({ runs }) => runs.some((r) => r.id === pushId && r.status === "completed"), group);
  assert.equal(requests.length, count + 2);
  assert.deepEqual(await actions(), { canManage: true, items: [] });
  console.log("Agent Git OK: a ChatBot response cannot request repository access or push approval");
  console.log("Version transition OK: private request persisted, manual send once, correct successor");
  for (const run of before.runs) assert.equal(saved.versionBindings[run.id], first.id);
  console.log("Versions OK: one initial version, inherited review history, release lock, restart, explicit suggestion adoption and Git scope");
}

async function checkClarification(executor, reviewer) {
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
  const managerContext = JSON.stringify(requests[count].body.messages);
  assert.match(managerContext, /ci-only/);
  assert.match(managerContext, /ci-next-feature/);
  assert.doesNotMatch(managerContext, /ci-next-delivery|ci-version-reviewed/);
  assert.equal(opened.askingVersionId, version);
  assert.equal(opened.clarification.requesterMemberId, senderMemberId);
  assert.equal(opened.clarification.turns[0].runId, first);
  const question = async () => (await api("/api/notifications", { token }))
    .find(item => item.kind === "question" && item.objectId === version);
  const reminder = await question();
  assert.equal(reminder.runId, first);
  assert.ok(!JSON.stringify(reminder).includes("ci-which-platform?"));
  const targetPath = "/api/notifications/" + reminder.id + "/target";
  assert.equal((await api(targetPath, { token })).body, "ci-which-platform?");
  await approve(400);
  await play(400);
  await stop();
  origin = await start(false);
  token = await login();
  assert.deepEqual((await loadBoard()).clarification, opened.clarification);
  assert.equal((await question()).id, reminder.id);
  await send("ci-linux-and-windows", '请确认网络条件\n!ask {"question":"ci-which-network?"}');
  await api(targetPath, { token, status: 404 });
  assert.notEqual((await question()).id, reminder.id);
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
  assert.equal(await question(), undefined);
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
  const plan = (title, tasks) => title + "\n!wave-plan " + JSON.stringify({ title, tasks });
  const verify = (decision, reason) => reason + "\n!wave-check " + JSON.stringify({ decision, reason });
  const wait = (ready) => waitForQueue(token, ready, group);
  const waveId = approved.waves[0].id;
  const firstPlan = plan("ci-wave-one", [
    { memberId: reviewer, instruction: "ci-wait-wave" },
    { memberId: executor, instruction: "ci-second-task" },
  ]);
  repliesForReview.push(firstPlan);
  const { runId } = await play(200);
  const running = await wait(({ queue, runs }) => {
    const planRun = runs.find((r) => r.id === runId);
    if (planRun && (planRun.status === "failed" || (planRun.status === "completed" && !queue.running && !queue.waiting.length))) {
      throw Error("Wave did not start first assignment: " + JSON.stringify({ status: planRun.status,
        error: planRun.errorMessage, pending: queue.pending.length, requests: requests.length - count }));
    }
    return queue.running && blocked?.name === "ci-wait-wave";
  }).catch(async (error) => {
    const progress = (await loadBoard()).waveProgress?.find((p) => p.waveId === waveId);
    throw new Error("Wave planning stopped: " + (progress?.reason || "unknown reason"), { cause: error });
  });
  const task = running.queue.running.runId;
  assert.equal(running.versionBindings[runId], version);
  assert.equal(running.versionBindings[task], version);
  assert.equal(requests.length, count + 5);
  assert.ok(JSON.stringify(requests[count + 3].body.messages).includes("ci-later-change"));
  await play(400);
  await api("/api/waves/" + waveId + "/advance", { token, status: 400, body: {} });
  await api(endpoint + "/pause", { token, body: {} });
  blocked.reply("ci-first-evidence");
  await wait(({ runs }) => runs.some((r) => r.id === task && r.status === "completed"));
  const paused = await loadBoard();
  assert.equal(paused.waves.find((w) => w.id === waveId).playState, "paused");
  assert.equal(requests.length, count + 5);
  await stop();
  origin = await start(false);
  token = await login();
  assert.deepEqual((await loadBoard()).waveProgress, paused.waveProgress);
  await save(200, { how: "ci-updated-during-wave" });
  repliesForReview.push("ci-second-evidence", "APPROVED", verify("next", "ci-first-accepted"),
    plan("ci-wave-two", [{ memberId: reviewer, instruction: "ci-last-task" }]),
    'ci-last-evidence\n!delivery {"files":["ci-offline.txt"],"tests":["ci-windows"]}', verify("complete", "ci-final-accepted"), passPrecheck());
  await play(200);
  const end = await wait(({ runs, queue }) => requests.length === count + 12 && !queue.running && !queue.waiting.length &&
    runs.filter((r) => r.status === "completed").length > 5);
  assert.equal(repliesForReview.length, 0);
  const wavePrompt = (i) => JSON.stringify(requests[count + i].body.messages);
  assert.ok(wavePrompt(5).includes("ci-second-task"));
  assert.ok(!wavePrompt(5).includes("ci-first-evidence"), "independent workers must not inherit each other’s results");
  assert.ok(wavePrompt(6).includes("ci-second-evidence"));
  assert.ok(wavePrompt(7).includes("ci-first-evidence") && wavePrompt(7).includes("ci-second-evidence"));
  assert.ok(wavePrompt(8).includes("ci-updated-during-wave"));
  assert.ok(wavePrompt(9).includes("ci-last-task"));
  assert.ok(wavePrompt(10).includes("ci-last-evidence"));
  const done = await loadBoard();
  assert.equal(done.versions.find((v) => v.id === version).status, "awaiting_acceptance");
  assert.deepEqual(done.waves.filter((w) => w.versionId === version).map((w) => w.status), ["done", "done"]);
  const records = done.waveProgress.flatMap((p) => p.tasks);
  assert.deepEqual(records.map((r) => r.memberId), [reviewer, executor, reviewer]);
  assert.equal(records[0].runId, task);
  for (const item of records) {
    assert.equal(end.versionBindings[item.runId], version);
    assert.equal(item.status, "completed");
  }
  assert.ok(!end.messages.some((msg) => /!wave-(plan|check)/.test(msg.content)));
  await play(400);
  await api(endpoint + "/release", { token, status: 400, body: {} });
  const decide = (action, reportId, status = 200, reason) => api(endpoint + "/acceptance", {
    token, status, body: { action, reportId, senderMemberId, reason },
  });
  const release = (status) => api(endpoint + "/release", { token, status, body: {} });
  const pending = await waitForAcceptance(loadBoard, version);
  const versionNotice = async expected => {
    const notifications = await api("/api/notifications", { token });
    const note = notifications.find(item => item.kind === "version_acceptance" && item.objectId === version);
    assert.ok(note);
    const path = "/api/notifications/" + note.id + "/target";
    const detail = await api(path, { token });
    assert.equal(detail.version.senderMemberId, senderMemberId);
    assert.deepEqual(detail.version.record, expected);
    return path;
  };
  const oldNotice = await versionNotice(pending);
  assert.equal(pending.report.waves.length, 2);
  assert.equal(pending.report.roadmap.how, "ci-updated-during-wave");
  assert.ok(pending.report.reported.files.includes("ci-offline.txt"));
  assert.ok(pending.report.missingTokens > 0);
  assert.ok(!end.messages.some((m) => m.content.includes("!precheck")));
  assert.match(wavePrompt(11), /ci-updated-during-wave/);
  await decide("approve", "stale", 400);
  await decide("reject", pending.reportId, 400);
  const rejected = await decide("reject", pending.reportId, 200, "ci-request-change");
  assert.equal(rejected.status, "rejected");
  await api(oldNotice, { token, status: 404 });
  await release(400);
  await decide("approve", pending.reportId, 400);
  await save(200, { what: "ci-revised-scope" });
  repliesForReview.push(passPrecheck());
  await decide("recheck", pending.reportId);
  const fresh = await waitForAcceptance(loadBoard, version, pending.reportId);
  assert.equal(fresh.report.roadmap.what, "ci-revised-scope");
  assert.notEqual(fresh.report.fingerprint, pending.report.fingerprint);
  await stop();
  origin = await start(false);
  token = await login();
  await decide("approve", pending.reportId, 400);
  const currentNotice = await versionNotice(fresh);
  assert.notEqual(currentNotice, oldNotice);
  const final = await decide("approve", fresh.reportId);
  await api(currentNotice, { token, status: 404 });
  assert.equal(final.status, "approved");
  assert.equal((await loadBoard()).versions.find((v) => v.id === version).status, "awaiting_release");
  await decide("approve", fresh.reportId, 400);
  assert.equal((await release(200)).status, "released");
  const closed = await loadBoard();
  assert.equal(closed.activeVersionId ?? null, null);
  assert.equal(closed.versions.length, 2);
  assert.deepEqual(closed.acceptance.find((record) => record.versionId === version), final);
  await decide("recheck", fresh.reportId, 400);
  await release(400);
  console.log("Acceptance OK: administrator precheck, evidence, human rejection, revision, restart, approval, manual release and lock");
  console.log("Wave OK: ordered dispatch, pause and restart, group review, acceptance and automatic next plan");
  console.log("Ask OK: scoped conversation, restart, reviewable draft, explicit approval and separate execution");
}

try {
  await writeFile(passwordFile, password, { mode: 0o600 });
  origin = await start(true);
  const token = await login();
  const { runIds, mockId, replies } = await mockRoundTrip(token);
  const held = await pauseAndPost(token, mockId);
  await stop();
  // Exercise upgrades from the shared member field using an offline mock.
  // A stored legacy ID must not become public or imply a successful resume.
  const legacySession = "12919346-9f1f-48f9-9a67-a26faaed409a";
  const fixture = new DatabaseSync(join(tmp, "data", "ohmyworkpanel.sqlite3"));
  try {
    assert.equal(fixture.prepare("UPDATE agent_profiles SET cli_session_id=? WHERE member_id=? AND adapter='mock'")
      .run(legacySession, mockId).changes, 1);
  } finally {
    fixture.close();
  }
  await rm(passwordFile);
  origin = await start(false);
  const restarted = await login();
  const saved = await api(group, { token: restarted });
  assert.deepEqual(saved.runs.filter((r) => runIds.includes(r.id)).map((r) => r.id), runIds);
  const members = await api(group + "/members", { token: restarted });
  const runs = await api(group + "/runs", { token: restarted });
  assert.ok(members.some((member) => member.id === mockId));
  assert.equal(runs.filter((run) => runIds.includes(run.id)).length, 2);
  for (const view of [saved, members, runs, await api("/api/settings", { token: restarted })]) {
    assert.ok(!JSON.stringify(view).includes(legacySession), "private CLI id returned by API");
    assert.doesNotMatch(JSON.stringify(view), /"cli_?session_?id"\s*:/i);
  }
  for (const run of [...saved.runs, ...runs]) {
    if (runIds.includes(run.id)) assert.equal(run.cliSession ?? null, null, "mock cannot resume a CLI");
  }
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
  const [signedIn] = await Promise.all([
    page.waitForResponse(origin + "/api/auth/login"),
    page.locator('.auth-form button[type="submit"]').click(),
  ]);
  assert.equal(signedIn.status(), 200);
  const browserToken = (await signedIn.json()).token;
  await api(group, { token: restarted, status: 401 });
  await page.locator(".pv-root #app #content").first().waitFor();
  await page.getByText(/本地模拟 Agent/).first().waitFor();
  await page.getByRole("group", { name: "交接卡片" }).filter({ hasText: "未交接" }).first().waitFor();
  const result = await resumeQueue(browserToken, held);
  console.log("Queue OK: pause, restart, manual jump, retain failure, retry with instructions, continue");
  await checkDelivery(browserToken, result);
  const reportMessage = page.locator("article.message").filter({ hasText: "CI retry succeeded" });
  await reportMessage.getByRole("button", {name: "交付结果", exact: true}).click();
  const reportCard = reportMessage.getByRole("region", {name: "交付结果", exact: true});
  await reportCard.getByText("src/ci-probe.txt", {exact: true}).waitFor();
  await reportCard.getByText("40", {exact: true}).waitFor();
  assert.doesNotMatch(await reportMessage.locator(".bubble").innerText(), /!delivery/);
  await reportMessage.getByRole("button", {name: "收起交付结果", exact: true}).click();
  await runControls(browserToken, held.botId);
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
  console.log("Packaged Web OK: browser, restart, delivery, run controls and rules");
  const reviewer = await checkRework(afterRestart, executor);
  await checkProjectVersions(executor);
  await checkClarification(executor, reviewer);
  const rig = {
    api, login, stop, tmp, requests, waitForQueue,
    restart: async () => {
      origin = await start(false);
      return login();
    },
    providerUrl: "http://127.0.0.1:" + provider.address().port + "/v1",
    replies: repliesForReview,
    hold: holdCollaboration,
    failure: failAssignment,
    waiting: () => blocked?.name === "ci-a2a",
    takeReply: () => {
      assert.equal(blocked?.name, "ci-a2a");
      const { reply } = blocked;
      blocked = null;
      return reply;
    },
  };
  await checkCollaboration(rig);
  const verified = await checkGoals(rig);
  await stop();
  scripted = null;
  const packageToken = await rig.restart();
  const recovered = await api(verified.path, { token: packageToken });
  assert.equal(recovered.status, "completed");
  assert.deepEqual(recovered.acceptance, verified.receipt);
  const before = requests.length;
  const { runIds: [mock] } = await api("/api/messages", {
    token: packageToken, body: { groupId: "ci-goal-project", senderMemberId: "ci-goal-owner",
      content: "ci-package-transport", mentionMemberIds: [verified.manager] },
  });
  const savedPackage = await waitForQueue(packageToken, state =>
    state.runs.some(r => r.id === mock && r.status === "completed"), "/api/groups/ci-goal-project");
  assert.ok(savedPackage.messages.some(m => m.parentRunId === mock && m.content.includes("本地模拟 Agent")));
  assert.equal(requests.length, before);
  console.log("Package recovery OK: goal acceptance persisted, mock never contacts fixture");
} finally {
  try {
    provider.close();
    provider.closeAllConnections();
    await browser?.close();
  } finally {
    await stop();
    // Windows may briefly retain the last directory handle after child exit.
    await rm(tmp, { recursive: true, force: true, maxRetries: 3 });
  }
}
console.log("Web smoke OK: auth, ordered mock runs, persisted replies, browser login and chat");
