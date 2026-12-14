// Copied only into the temporary CI build, before Tauri embeds the frontend.
const invoke = (name, args) => window.__TAURI_INTERNALS__.invoke(name, args)
const identifier = "CI_IDENTIFIER"
const endpoint = "CI_ENDPOINT"
const assert = {
  ok(value) { if (!value) throw Error("Failed condition") },
  equal(value, expected) { if (value !== expected) throw Error("Expected " + expected) },
  notEqual(value, other) { if (value === other) throw Error("Duplicate request") },
  deepEqual(value, expected) {
    // Only arrays of strings are compared here.
    this.equal(JSON.stringify(value), JSON.stringify(expected))
  },
  match(value, pattern) { this.ok(pattern.test(value)) },
}

async function signal(message) {
  const response = await fetch(endpoint, { method: "POST", body: message })
  assert.ok(response.ok)
  return response.text()
}

async function checkFlows() {
  const board = (groupId) => invoke("get_version_board", { groupId })
  async function waitForBoard(ready, label) {
    for (let i = 0; i < 150; i++) {
      const result = ready(await board("wave"))
      if (result) return result
      await new Promise((resolve) => setTimeout(resolve, 100))
    }
    throw Error("Timed out waiting for " + label)
  }
  async function send(groupId, content) {
    const sent = await invoke("send_message", {
      groupId, senderMemberId: groupId + "-user", content, mentionMemberIds: [],
    })
    assert.equal(sent.runIds.length, 1)
    return sent.runIds[0]
  }

  const { activeVersionId: versionId } = await board("wave")
  assert.ok(versionId)
  const draftRun = await send("wave", "tray-flow-draft")
  const draft = await waitForBoard((snap) => snap.clarification?.draft, "roadmap")
  assert.equal(draft.runId, draftRun)
  assert.equal(draft.what, "tray-feature")
  const { how, who, oneLiner } = draft
  const saved = await invoke("update_version_roadmap", {
    versionId, input: { how, who, oneLiner, what: "edited", reviewedDraftRunId: draftRun },
  })
  assert.equal(saved.what, "edited")
  const senderMemberId = "wave-user"
  const authorized = await invoke("approve_version_waves", {
    versionId, senderMemberId, waves: [{ title: "tray-wave" }],
  })
  assert.equal(authorized.version.status, "ready")
  await invoke("play_version", { versionId, senderMemberId })
  const end = await waitForBoard((snap) =>
    snap.versions.find((v) => v.id === versionId)?.status === "awaiting_acceptance" && snap,
  "manual acceptance")
  assert.deepEqual(end.waves.filter((w) => w.versionId === versionId).map((w) => w.status), ["done"])
  const tasks = end.waveProgress.flatMap((progress) => progress.tasks)
  assert.deepEqual(tasks.map((task) => [task.memberId, task.status]), [["wave-worker", "completed"]])
  console.error("Tray Wave OK: reviewed draft, completed assignment, awaiting user acceptance")

  assert.ok((await board("peer")).activeVersionId)
  assert.ok((await board("origin")).activeVersionId)
  await send("origin", "tray-flow ask current version of native-peer")
}

async function probe(resume) {
  if (resume) assert.match(resume, /^[a-f0-9-]{36}$/)
  if (!resume) {
    await invoke("create_desktop_admin", { username: "traytester", password: crypto.randomUUID() })
    const startup = await invoke("finish_desktop_setup")
    assert.equal(startup.step, "ready")
    assert.equal(startup.username, "traytester")
    const feed = () => invoke("list_notifications")
    const relevant = (items) => items.filter((item) => item.groupId === "tray-group" && item.kind === "completed")
    // Restored synthetic runs have no personal dispatch receipt.
    assert.equal(relevant(await feed()).length, 0)
    const requests = []
    for (const content of ["Tray A", "Tray B"]) {
      const sent = await invoke("send_message", {
        groupId: "tray-group", senderMemberId: "tray-user", content, mentionMemberIds: ["tray-agent"],
      })
      assert.equal(sent.runIds.length, 1)
      requests.push(sent.runIds[0])
    }
    assert.notEqual(requests[0], requests[1])
    let items = []
    for (let i = 0; i < 100; ++i) {
      items = relevant(await feed())
      if (items.length >= 2) break
      await new Promise((resolve) => setTimeout(resolve, 100))
    }
    assert.equal(items.length, 2)
    assert.equal(new Set(items.map((item) => item.id)).size, 2)
    let last = 0
    for (const runId of requests) {
      const item = items.find((notice) => notice.runId === runId)
      assert.equal(item?.read, false)
      const target = await invoke("notification_target", { id: item.id })
      assert.equal(target.runId, runId)
      assert.equal(target.groupId, "tray-group")
      const trace = await invoke("monitor_trace", { runId })
      const node = trace.nodes.find((entry) => entry.id === runId)
      assert.equal(node?.status, "completed")
      assert.ok(node.startedAt >= last && node.completedAt >= node.startedAt)
      assert.equal(item.createdAt, node.completedAt)
      last = node.completedAt
    }
    const first = items[0].id
    await invoke("read_notifications", { mark: { ids: [first] } })
    const updated = relevant(await feed())
    assert.deepEqual(updated.map((item) => item.id), items.map((item) => item.id))
    for (const item of updated) assert.equal(item.read, item.id === first)
    console.error("Tray inbox OK: two native dispatch notices, linked traces, one read")
    await checkFlows()
  }
  const goal = await (async (goalId) => {
    if (goalId) {
      const current = await invoke("get_goal", { goalId })
      if (current.groupId !== "tray-group" || current.status !== "paused" ||
          current.rounds.length !== 1 || !current.pauseReason) {
        throw new Error("Missing explicit pause after inconclusive mock response")
      }
      return invoke("start_goal", { goalId })
    }
    const groupId = "tray-group"
    const { id } = await invoke("create_goal", {
      input: {
        groupId,
        objective: "Tray smoke",
        autoAdvance: true,
        requireApprovalEachRound: false,
      },
    })
    return invoke("start_goal", { goalId: id })
  })(resume)
  assert.equal(goal.groupId, "tray-group")
  assert.equal(goal.status, "active")
  assert.equal(goal.autoAdvance, true)
  assert.match(goal.id, /^[a-f0-9-]{36}$/)
  return goal.id
}

async function main() {
  assert.match(identifier, /^com\.ohmyworkpanel\.ci[a-f0-9]{32}$/)
  assert.equal(await invoke("plugin:app|identifier"), identifier)
  const action = await signal("ready")
  if (action === "idle") return
  assert.equal(action, "start")
  const goal = await probe()
  assert.equal(await signal("paused-check:" + goal), "resume")
  assert.equal(await probe(goal), goal)
  await signal("resumed:" + goal)
}

main().catch((error) => signal("failed:" + (error.stack || String(error)).slice(0, 500)))
