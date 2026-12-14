// Use the packaged WebView's real Tauri command surface, without changing scheduler timing.
import assert from "node:assert/strict"
import { chromium } from "playwright-core"

const port = Number(process.argv[2])
assert(Number.isInteger(port) && port > 0 && port <= 65535)
const browser = await chromium.connectOverCDP("http://127.0.0.1:" + port, { timeout: 10000 })
async function checkFlows(page) {
  const invoke = (name, args) =>
    page.evaluate(([name, args]) => window.__TAURI_INTERNALS__.invoke(name, args), [name, args])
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

async function probe() {
  const pages = browser.contexts().flatMap((context) => context.pages())
  assert.equal(pages.length, 1)
  const [page] = pages
  assert.match(page.url(), /^https?:\/\/tauri\.localhost\//)
  const identifier = process.argv[3]
  assert.match(identifier, /^com\.ohmyworkpanel\.ci[a-f0-9]{32}$/)
  const actual = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("plugin:app|identifier"))
  assert.equal(actual, identifier, "unexpected application for the Windows probe")
  const resume = process.argv[4]
  if (resume) assert.match(resume, /^[a-f0-9-]{36}$/)
  if (!resume) {
    const startup = await page.evaluate(async () => {
      const { invoke } = window.__TAURI_INTERNALS__
      await invoke("create_desktop_admin", { username: "traytester", password: crypto.randomUUID() })
      return invoke("finish_desktop_setup")
    })
    assert.equal(startup.step, "ready")
    assert.equal(startup.username, "traytester")
    const feed = () => page.evaluate(() => window.__TAURI_INTERNALS__.invoke("list_notifications"))
    const relevant = (items) => items.filter((item) => item.groupId === "tray-group" && item.kind === "completed")
    // Restored synthetic runs have no personal dispatch receipt.
    assert.equal(relevant(await feed()).length, 0)
    const requests = []
    for (const content of ["Tray A", "Tray B"]) {
      const sent = await page.evaluate((content) => window.__TAURI_INTERNALS__.invoke("send_message", {
        groupId: "tray-group", senderMemberId: "tray-user", content, mentionMemberIds: ["tray-agent"],
      }), content)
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
      const target = await page.evaluate((id) =>
        window.__TAURI_INTERNALS__.invoke("notification_target", { id }), item.id)
      assert.equal(target.runId, runId)
      assert.equal(target.groupId, "tray-group")
      const trace = await page.evaluate((id) =>
        window.__TAURI_INTERNALS__.invoke("monitor_trace", { runId: id }), runId)
      const node = trace.nodes.find((entry) => entry.id === runId)
      assert.equal(node?.status, "completed")
      assert.ok(node.startedAt >= last && node.completedAt >= node.startedAt)
      assert.equal(item.createdAt, node.completedAt)
      last = node.completedAt
    }
    const first = items[0].id
    await page.evaluate((id) =>
      window.__TAURI_INTERNALS__.invoke("read_notifications", { mark: { ids: [id] } }), first)
    const updated = relevant(await feed())
    assert.deepEqual(updated.map((item) => item.id), items.map((item) => item.id))
    for (const item of updated) assert.equal(item.read, item.id === first)
    console.error("Tray inbox OK: two native dispatch notices, linked traces, one read")
    await checkFlows(page)
  }
  const goal = await page.evaluate(async (goalId) => {
    const { invoke } = window.__TAURI_INTERNALS__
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
  }, resume)
  assert.equal(goal.groupId, "tray-group")
  assert.equal(goal.status, "active")
  assert.equal(goal.autoAdvance, true)
  assert.match(goal.id, /^[a-f0-9-]{36}$/)
  process.stdout.write(goal.id)
}

try {
  await probe()
} finally {
  await browser.close()
}
