// Exercise the production desktop bundle with a deterministic Tauri transport.
// SQLite transitions are covered by accounts::desktop tests, not by this fake.
import assert from "node:assert/strict";
import { captureDesktop } from "./desktop-bundle.mjs";
import { chromium } from "playwright-core";

const desktop = captureDesktop(process.argv[2]);
const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 390, height: 740 } });
  page.setDefaultTimeout(7000);
  let fixtureRead = false;
  let extraNotice;
  let updateCandidate;
  const installCalls = [];
  const checkBoundaries = async (view) => {
    const name = /克隆(?:项目)?群|复制(?:项目)?群(?:组|聊)?$|备份|跨设备迁移|迁移(?:全部|数据)|整机恢复/;
    for (const role of ["button", "link", "menuitem", "checkbox", "switch", "tab"]) {
      assert.equal(await view.getByRole(role, { name }).count(), 0, "unsupported desktop action: " + role);
    }
  };
  let noticeDecision = "";
  let goalDecision = "";
  let versionDecision = "";
  const calls = [];
  const errors = [];
  let state = { step: "admin" };
  let installed = false;
  let confirmedClis = [];
  let codexKeySet = false;
  let botConfigured = false;
  const defaultCodexEndpoint = "https://api.openai.com/v1";
  let codexEndpoint = defaultCodexEndpoint;
  const deepseekEndpoint = "https://api.deepseek.com/v1";
  const opencodeEndpoint = "https://opencode.ai/zen/go/v1";
  const group = {
    id: "seed-group-ohmyworkpanel", name: "我的引导群", groupKind: "chat", isSystem: true,
    workspacePath: "", ownerMemberId: "owner", adminMemberId: "responder",
  };
  const roles = [
    { adapter: "codex", name: "Codex", roleDescription: "代码实现" },
    { adapter: "claude-code", name: "Claude Code", roleDescription: "需求分析" },
  ];
  let availableRoles = roles;
  const createdGroups = [];
  const createdStates = new Map();
  const workerPrompts = new Map();
  const efforts = new Map();
  const panelTools = new Map();
  const cliLimits = new Map();
  let reopenedProject;
  const projectRequests = [];
  const queueActions = [];
  const knowledgeReads = [];
  const knowledge = {
    id: "entry-internal", groupId: "group-2", sourceMemberId: "Claude Code",
    title: "离线部署", content: "旧经验 <img> 仍可查", tags: "上线,部署", createdAt: 10, updatedAt: 20,
  };
  const goalActions = [];
  const goalRows = [];
  const noLimits = { maxRounds: 0, maxWallTimeMs: 0, maxTokens: 0, maxNoProgressRounds: 0, maxConsecutiveFailures: 0 };
  const finishGoalRound = goal => {
    const index = goal.rounds.length;
    const progress = index === 0;
    goal.inFlightRunId = null;
    const evidence = progress ? [] : ["通过离线构建", "<img>第 " + (index + 1) + " 轮验收"];
    goal.rounds.push({ index, evidence, verdict: progress ? "progress" : "goal_met", tokensUsed: 24, finishedAt: 2 + index,
      summary: progress ? "已检查构建" : "请核查测试结果" });
    goal.status = progress ? "awaiting_approval" : "awaiting_acceptance";
    if (progress) {
      const plan = "复查失败后调整离线验收步骤";
      goal.work = {
        plan, priority: "high",
        history: [
          { roundIndex: 0, plan: "检查网络", priority: "normal", action: "assign", memberId: "departed-id",
            status: "failed", summary: "离线请求被拒绝", instruction: "private-input" },
          { roundIndex: 1, plan, priority: "high", action: "reassign", memberId: "Codex",
            status: "planned", instruction: "private-command", runId: "private-run-id" },
        ],
      };
    } else if (index === 1) {
      Object.assign(goal.work.history.at(-1), { status: "completed", summary: "<img>成员公开回执" });
    }
    if (!progress) goal.acceptance = { decisionId: "private-token-" + index, roundIndex: index, evidence };
  };
  let gitOps;
  const gitDecisions = [];
  const queueItem = (runId, instruction, error = null) => ({
    runId, instruction, agentMemberId: "Codex", requesterMemberId: "owner", error, priority: false,
  });
  const deliveryCalls = [];
  const ruleSaves = [];
  const humanReviews = [];
  const versionActions = [];
  let versionBoard;
  const commitSha = "0123456789abcdef".repeat(4);
  const gitCalls = [];
  const publishCalls = [];
  const stagedPaths = ["M  src/目录/" + "a".repeat(95) + ".ts", "D  old <code>.txt"];
  const publishedSha = "5".repeat(64);
  const snapshotRef = "refs/ohmyworkpanel/releases/" + "bd".repeat(32);
  const snapshotSha = "ab".repeat(32);
  const snapshotPaths = ["M src/目录/" + "long".repeat(30) + ".ts", "A 其他群/新文件.txt", "D Removed.log"];
  let badSnapshot = false;
  let publishPreview;
  let emptyStage = false;
  const roadmapCalls = [];
  const acceptanceCalls = [];
  const privateRequests = [];
  const waitingCalls = [];
  let failAcceptance = false;
  const acceptanceRecord = (version, reportId, status, waves = versionBoard.waves) => ({
    versionId: version.id, reportId, status, adminMemberId: "Claude Code", reason: "", issues: [], risks: [],
    report: {
      fingerprint: "server-only-id", roadmap: { name: version.name, what: version.what, who: "桌面组", how: "回环验证", oneLiner: "汇总交付" },
      waves: waves.filter(w => w.versionId === version.id).map(w => ({ ...w, summary: "本轮已交付" })),
      requirements: 3, completed: 2, runs: 5, elapsedMs: 0, missingElapsed: 1, tokens: null, missingTokens: 5,
      adapter: { files: ["src/native.ts"], tests: ["单测通过"], artifacts: ["native.zip"], diffs: 1 },
      reported: { files: ["<strong>agent</strong>" + "a".repeat(150)], tests: ["手工验证"], artifacts: ["agent.zip"], diffs: 0 },
      problems: ["仍有未完成需求"], truncated: true,
    },
  });
  let failRoadmap = false;
  const projectVersion = (id, name, status = "planning") => ({
    id, name, status, groupId: reopenedProject.group.id, kind: "virtual", oneLiner: "", what: "计划 " + name, who: "", how: "",
    createdAt: 1, updatedAt: 1,
  });
  let groupRules;
  const noEvidence = { files: [], diff: null, tokens: null, tests: [], artifacts: [] };
  const adapterEvidence = {
    files: ["src/adapter.ts"], diff: "+ <em>literal diff</em>\n- " + "text".repeat(40),
    tokens: 27, tests: ["adapter test passed"], artifacts: ["adapter.zip"],
  };
  const reportedEvidence = {
    files: ["src/report.ts"], diff: "- removed", tokens: null,
    tests: ["Agent test passed"], artifacts: ["report.html"],
  };
  const stoppedRuns = [];
  const projectRun = (runId, appended = []) => {
    const groupId = reopenedProject.group.id;
    const outputMessageId = "output-" + runId;
    reopenedProject.queue.running = {
      runId, agentMemberId: "Codex", requesterMemberId: "owner", appended, warningId: null,
    };
    reopenedProject.runs.push({
      id: runId, groupId, agentMemberId: "Codex", rootMessageId: "request", outputMessageId,
      status: "running", phase: "streaming", createdAt: 2, startedAt: 2, depth: 0,
    });
    reopenedProject.messages.push({
      id: outputMessageId, groupId, senderMemberId: "Codex", parentRunId: runId, content: "当前进度 " + runId,
      status: "streaming", hasArtifact: true, createdAt: 3,
    });
  };
  const interrupt = (id, status) => {
    const { queue, runs, messages } = reopenedProject;
    assert.equal(queue.running.runId, id);
    runs.find(run => run.id === id).status = status;
    messages.find(message => message.parentRunId === id).status = status;
    queue.pending.push({
      ...queueItem(id, "检查源文件"), resumable: status === "interrupted", appended: queue.running.appended,
    });
    queue.appendHistory ??= {};
    queue.appendHistory[id] = queue.running.appended;
    queue.running = null;
  };
  let failProbe = false;
  page.on("pageerror", (error) => errors.push(error.message));
  await page.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== "http://desktop.test") return route.abort();
    const name = url.pathname === "/" ? "index.html" : url.pathname.slice(1);
    const resource = desktop.get(name);
    return resource ? route.fulfill(resource) : route.abort();
  });
  await page.exposeFunction("desktopInvoke", async (name, args) => {
    calls.push(name);
    switch (name) {
      case "desktop_startup": return state;
      case "create_desktop_admin":
        assert.equal(state.step, "admin");
        assert.equal(args.username, "alice");
        assert.equal(args.password, "test-local-passphrase");
        return state = { step: "environment", username: args.username };
      case "desktop_environment":
        if (failProbe) throw new Error("检测暂不可用");
        return { nodePath: "node", confirmedClis, codexKeySet, clis: [
          { cli: "codex", label: "Codex CLI", present: true },
          { cli: "claude", label: "Claude Code CLI", present: installed },
        ] };
      case "desktop_set_cli_confirmed":
        assert.ok(installed);
        assert.equal(args.cli, "claude");
        assert.equal(typeof args.confirmed, "boolean");
        confirmedClis = args.confirmed ? [args.cli] : [];
        return;
      case "desktop_install_cli":
        assert.equal(args.cli, "claude");
        if (calls.filter(c => c === name).length === 1) throw new Error("安装失败");
        installed = true;
        return;
      case "desktop_preview_config": {
        if (args.raw === "invalid") throw new Error("配置格式无效");
        const { agents, codex } = JSON.parse(args.raw);
        if (agents) {
          const { adapter, apiKey } = agents[0];
          assert.ok(apiKey === "synthetic-secret");
          if (adapter === "codex") {
            return { token: "key", changes: [{ label: "Codex", model: null, replacesKey: true, endpoint: codexEndpoint }] };
          }
          if (adapter === "chatbot-opencode-go") {
            return { token: "opencode", changes: [
              { label: "OpenCode Go ChatBot", model: null, replacesKey: true, endpoint: opencodeEndpoint },
            ] };
          }
          assert.equal(adapter, "chatbot-deepseek");
          return { token: "manual", changes: [
            { label: "DeepSeek ChatBot", model: null, replacesKey: true, endpoint: deepseekEndpoint },
          ] };
        }
        return { token: codex.apiKey ? "key" : "import", changes: [
          { label: "Codex", model: codex.model ?? null, replacesKey: Boolean(codex.apiKey), endpoint: codex.apiKey ? codexEndpoint : null },
        ] };
      }
      case "desktop_confirm_config":
        assert.ok(["manual", "key", "import"].includes(args.token));
        if (args.token === "manual") botConfigured = true;
        if (args.token === "key") codexKeySet = true;
        return;
      case "desktop_resume_setup":
        assert.ok(["chat", "empty"].includes(state.guideAccess));
        return state = { step: "environment", username: state.username };
      case "finish_desktop_setup":
        assert.equal(state.step, "environment");
        return state = { step: "ready", username: state.username,
          guideAccess: codexKeySet || confirmedClis.length ? "project" : botConfigured ? "chat" : "empty",
        };
      case "download_update":
        installCalls.push({ name, args });
        return "isolated-package.exe";
      case "exit_and_install":
        installCalls.push({ name, args });
        throw new Error("Controlled installer refusal");
      case "check_for_update":
        return updateCandidate ? { enabled: true, hasUpdate: true, currentVersion: "2.1.2", latestVersion: updateCandidate,
          notes: "离线更新检查", downloadUrl: "https://updates.invalid/setup.exe", sha256: "f".repeat(64) } :
          { enabled: false, hasUpdate: false, currentVersion: "2.1.2" };
      case "monitor_alerts":
        return { limits: { cpu: 90, memory: 90, disk: 90, networkMib: 100, tokens: 1000, usdMicros: 500000 },
          active: ["tokens", "usdMicros"], missing: ["disk"], knownTokens: 1000,
          knownUsdMicros: 500000, unknownRuns: 0, incompleteCosts: 0 };
      case "runtime_metrics":
        return { onlineUsers: null, runnerSupported: true, tools: [
          { id: "codex", name: "Codex CLI", installed: true, members: 4, blocked: 1 },
          { id: "opencode", name: "OpenCode", installed: false, members: 2, blocked: 0 },
        ] };
      case "host_metrics":
        return { ts: Date.now(), cpuPct: 12.5, memory: { available: 1024, total: 4096 },
          disk: null, receivedPerSec: 0, sentPerSec: 2048 };
      case "notification_target":
        if (args.id === "login-note") return { id: args.id, groupId: "offline", runId: "login-run",
          actor: "离线成员", body: "", status: "failed", createdAt: 95 };
        if (args.id === "ask-note") return { id: args.id, groupId: "offline", objectId: "ask-version",
          runId: "ask-turn", actor: "离线成员", body: "哪些平台需要支持？", status: "question", createdAt: 80 };
        if (args.id === "version-note") return { id: args.id, groupId: "offline", objectId: "notice-version",
          actor: "版本终验", status: "version_acceptance", createdAt: 93,
          version: { senderMemberId: "owner",
            record: acceptanceRecord({ id: "notice-version", name: "版本通知验收" }, "report-inbox", "pending", []) } };
        if (args.id === "goal-note") return { id: args.id, groupId: "offline", objectId: "notice-goal",
          decisionId: "notice-evidence", actor: "项目目标", body: "目标证据已准备", status: "goal_acceptance", createdAt: 92 };
        if (args.id === "review-note") return { id: args.id, groupId: "offline", messageId: null,
          runId: "desktop-review", actor: "离线成员", body: "审批内容", status: "awaiting_review", createdAt: 95 };
        assert.equal(args.id, "notice-1");
        return { id: args.id, groupId: "offline", messageId: null, runId: "notification-task",
          actor: "离线成员", body: "这次运行的公开答复", status: "completed", createdAt: 100 };
      case "read_notifications":
        assert.deepEqual(args.mark.ids, ["notice-1"]);
        fixtureRead = true;
        return [{ id: "notice-1", kind: "completed", groupName: "离线项目", groupId: "offline",
          runId: "notification-task", createdAt: 100, read: true }];
      case "list_notifications":
        return [...(extraNotice ? [{ id: extraNotice, kind: "failed", groupName: "离线项目", groupId: "offline",
          runId: extraNotice, createdAt: 101, read: false }] : []), { id: "notice-1", kind: "completed", groupName: "离线项目", groupId: "offline",
          runId: "notification-task", createdAt: 100, read: fixtureRead },
          { id: "login-note", kind: "login_expired", groupId: "offline", groupName: "离线项目",
            runId: "login-run", createdAt: 95, read: true },
          ...noticeDecision ? [] : [{ id: "review-note", kind: "review", groupId: "offline",
            groupName: "离线项目", runId: "desktop-review", createdAt: 95, read: true }],
          ...goalDecision ? [] : [{ id: "goal-note", kind: "goal_acceptance", groupId: "offline",
            groupName: "离线项目", objectId: "notice-goal", createdAt: 92, read: true }],
          ...versionDecision ? [] : [{ id: "version-note", kind: "version_acceptance", groupId: "offline",
            groupName: "离线项目", objectId: "notice-version", createdAt: 93, read: true }],
          { id: "ask-note", kind: "question", groupId: "offline", runId: "ask-turn",
            groupName: "离线项目", objectId: "ask-version", createdAt: 80, read: true },
          { id: "notice-mention", kind: "mention", groupName: "离线项目", groupId: "offline",
            messageId: "mentioned-message", createdAt: 90, read: true }];
      case "monitor_trace":
        assert.equal(args.runId, "monitored-run");
        return { linked: true, nodes: [{ id: args.runId, member: "历史执行成员", status: "completed",
          role: "delegate", parent: "earlier-request", retryOf: "previous-run", createdAt: 100, startedAt: 120,
          completedAt: 130, phases: [{ name: "streaming", at: 125 }] }] };
      case "platform_report": {
        const { from, to, by, offset } = args.window;
        assert.ok(from < to && offset === 0);
        const totals = { runs: 4, agents: 1, completed: 2, failed: 1, running: 1, queued: 0, other: 0, timed: 2, meanMs: 78,
          knownTokens: 29, unknownRuns: 3, knownUsdMicros: 1234, incompleteCosts: 2 };
        return { totals, totalRows: by === "global" ? 0 : 1, rows: by === "global" ? [] :
          [{ id: "monitored-run", name: "历史执行成员", lastAt: from, counts: totals }] };
      }
      case "export_logs":
        assert.equal(args.query.snapshot, "mock-snapshot");
        assert.equal("path" in args, false);
        return null;
      case "search_logs": {
        const rows = [{ id: "platform", level: "info", source: "platform", message: "全局日志样本", createdAt: 1 }];
        const entries = args.query.text === "empty-filter" ? [] : rows;
        return { entries, total: entries.length, snapshot: "mock-snapshot", expired: false };
      }
      case "list_logs": return [{ id: "platform", level: "info", source: "platform", message: "全局日志样本", createdAt: 1 }];
      case "count_logs": return 1;
      case "clear_logs": throw new Error("Unexpected log deletion");
      case "query_experiences": {
        knowledgeReads.push(args);
        return args.groupId === knowledge.groupId && (!args.query || args.query === "上线") ? [knowledge] : [];
      }
      case "save_experience":
      case "delete_experience": throw new Error("Knowledge cannot be written directly");
      case "preview_group_deletion_cmd": {
        assert.deepEqual(args, { groupId: "group-2" });
        const { name, workspacePath, archived } = reopenedProject.group;
        return {
          groupId: args.groupId, name, workspacePath, archived, running: 0, queued: 0, waiting: 0, goals: 0,
          confirmation: "dedicated-deletion", blockedReason: null,
        };
      }
      case "delete_project_group_cmd":
        assert.deepEqual(args, { groupId: "group-2", name: "更名后的团队", confirmation: "dedicated-deletion" });
        createdStates.delete(args.groupId);
        reopenedProject = createdStates.get("group-3");
        return { groupId: args.groupId };
      case "preview_group_archive_cmd": {
        assert.equal(args.groupId, "group-2");
        assert.equal(args.archived, !createdStates.get(args.groupId).group.archived);
        return {
          groupId: args.groupId, archived: args.archived,
          running: 0, queued: 0, waiting: 0, goals: args.archived ? 1 : 0,
          confirmation: args.archived ? "archive-snapshot" : null, blockedReason: null,
        };
      }
      case "apply_group_archive_cmd": {
        assert.equal(args.groupId, "group-2");
        assert.equal(args.confirmation, args.archived ? "archive-snapshot" : null);
        const selected = createdStates.get(args.groupId).group;
        selected.archived = args.archived;
        return selected;
      }
      case "refresh_member_model_catalog": {
        const member = createdStates.get(args.groupId).members.find(m => m.id === args.memberId);
        assert.deepEqual(args.input, { expectedAdapter: member.adapter });
        return { memberId: member.id, adapter: member.adapter, source: "live", models: ["fixture/from-cli"] };
      }
      case "set_member_model_choice": {
        const member = createdStates.get(args.groupId).members.find(m => m.id === args.memberId);
        assert.deepEqual(args.input, {
          expectedAdapter: member.adapter, expectedModel: member.model ?? null,
          model: member.model ? null : "fixture/desktop-model:1",
        });
        member.model = args.input.model;
        return member;
      }
      case "get_member_cli_limits":
      case "set_member_cli_limits": {
        const member = createdStates.get(args.groupId).members.find(m => m.id === args.memberId);
        if (args.input) {
          assert.deepEqual(args.input, {
            expectedAdapter: member.adapter,
            expectedRestricted: cliLimits.get(member) ?? false,
            restricted: true,
          });
          cliLimits.set(member, args.input.restricted);
        }
        return { memberId: member.id, adapter: member.adapter, restricted: cliLimits.get(member) ?? false };
      }
      case "get_member_panel_tools":
      case "set_member_panel_tools": {
        const member = createdStates.get(args.groupId).members.find(m => m.id === args.memberId);
        if (args.input) {
          const { expected, ...settings } = args.input;
          assert.deepEqual(expected, panelTools.get(member) ?? { contextLookup: true, gitActions: true, crossGroup: true });
          panelTools.set(member, settings);
        }
        return panelTools.get(member) ?? { contextLookup: true, gitActions: true, crossGroup: true };
      }
      case "get_member_effort":
      case "set_member_effort": {
        const member = createdStates.get(args.groupId).members.find(m => m.id === args.memberId);
        if (args.input) {
          assert.equal(args.input.expectedAdapter, member.adapter);
          efforts.set(member, args.input.effort);
        }
        return { memberId: member.id, adapter: member.adapter, effort: efforts.get(member) ?? null };
      }
      case "switch_member_cli": {
        const member = createdStates.get(args.groupId).members.find(m => m.id === args.memberId);
        assert.equal(member.adapter, args.input.expectedAdapter);
        assert.equal(args.input.adapter, "claude-code");
        efforts.delete(member);
        member.adapter = args.input.adapter;
        return member;
      }
      case "list_worker_profiles":
        return (createdStates.get(args.groupId)?.members ?? [])
          .filter(m => m.kind === "agent" && m.isActive)
          .map(m => ({ memberId: m.id, avatar: null }));
      case "get_worker_profile":
      case "update_worker_profile": {
        const selected = createdStates.get(args.groupId).members.find(m => m.id === args.memberId);
        assert.equal(selected.kind, "agent");
        if (args.input) {
          assert.equal(args.input.displayName, selected.displayName);
          assert.equal(args.input.avatar, null);
          selected.roleDescription = args.input.roleDescription;
          workerPrompts.set(selected, args.input.systemPrompt);
        }
        return { displayName: selected.displayName, roleDescription: selected.roleDescription ?? "",
          systemPrompt: workerPrompts.get(selected) ?? "", avatar: null };
      }
      case "list_group_profiles_cmd":
        return [...createdStates.values()].map(({ group }) => ({
          groupId: group.id, name: group.name, avatar: null, canEdit: !group.archived, canManage: true,
        }));
      case "scene_history_cmd": {
        assert.equal(args.groupId, reopenedProject.group.id);
        assert.equal(args.page.memberId, "Codex");
        const older = !!args.page.beforeRunId;
        if (older) assert.equal(args.page.beforeRunId, "latest");
        return {
          totalRuns: 2, completed: 2, running: 0, queued: 0, knownTokens: 19, unknownRuns: 1, hasMore: !older,
          runs: [{ runId: older ? "older" : "latest", status: "completed", createdAt: 1,
            elapsedMs: older ? 12 : null, tokens: older ? 19 : null }],
        };
      }
      case "update_group_scene_cmd": {
        assert.equal(args.groupId, reopenedProject.group.id);
        assert.equal(args.input.revision, reopenedProject.scene?.revision ?? "");
        reopenedProject.scene = { ...args.input, revision: "room-saved" };
        return reopenedProject.scene;
      }
      case "update_group_profile_cmd": {
        assert.deepEqual(args, { groupId: "group-2", name: "更名后的团队", avatar: null });
        const selected = createdStates.get(args.groupId).group;
        selected.name = args.name;
        return { ...args, canEdit: true, canManage: true };
      }
      case "bootstrap":
        if (reopenedProject) return { groups: [reopenedProject.group, createdStates.get("group-1").group] };
        // Resuming setup after creating a chat must still open the tutorial first.
        if (codexKeySet && state.guideAccess) {
          return { groups: [{ ...group, id: "other", name: "已有聊天群", isSystem: false }, group] };
        }
        return { groups: state.guideAccess ? [group] : [] };
      case "create_group": {
        createdGroups.push(args.input);
        const { name, groupKind, workspacePath, presetRoles = [] } = args.input;
        const id = "group-" + createdGroups.length;
        const result = {
          group: { id, name, groupKind, workspacePath, ownerMemberId: "owner", adminMemberId: presetRoles[0] ?? null },
          members: [{ id: "owner", groupId: id, kind: "user", isActive: true, displayName: "alice" },
            ...presetRoles.map(name => ({
              id: name, groupId: id, kind: "agent", displayName: name, isActive: true,
              adapter: roles.find(role => role.name === name).adapter,
            }))],
          messages: [], runs: [],
        };
        createdStates.set(id, result);
        return result;
      }
      case "get_group_state": {
        if (createdStates.has(args.groupId)) return createdStates.get(args.groupId);
        assert.equal(args.groupId, group.id);
        const chatbot = state.guideAccess === "chat";
        const responder = {
          id: "responder", kind: chatbot ? "chatbot" : "agent", isActive: true,
          adapter: chatbot ? "chatbot-deepseek" : codexKeySet ? "codex" : "claude-code",
          displayName: chatbot ? "DeepSeek ChatBot" : codexKeySet ? "Codex" : "Claude",
        };
        return {
          group, queue: { pending: [], waiting: [] },
          runs: chatbot ? [{
            id: "chat-interrupted", groupId: group.id, agentMemberId: "responder",
            status: "interrupted", rootMessageId: "question", outputMessageId: "partial",
            startedAt: 2, completedAt: 4, depth: 0,
          }] : [], members: [
            { id: "owner", groupId: group.id, kind: "user", displayName: "alice", isActive: true }, responder,
            ...(!chatbot && codexKeySet ? [{ id: "helper", kind: "agent", isActive: true, displayName: "Claude Code" }] : []),
          ],
          messages: [{ id: "m1", senderMemberId: "responder", content: "欢迎来到引导群", createdAt: 1, status: "completed" },
            ...(chatbot ? [
              { id: "question", groupId: group.id, senderMemberId: "owner", content: "上次问题", createdAt: 2, status: "completed" },
              { id: "partial", groupId: group.id, parentRunId: "chat-interrupted", senderMemberId: "responder",
                content: "保留上次输出", createdAt: 3, status: "interrupted" },
            ] : []),
          ],
        };
      }
      case "retry_run":
        assert.equal(args.runId, "chat-interrupted");
        return "chat-new-attempt";
      case "set_run_review": {
        if (args.runId === "desktop-review") {
          assert.equal(noticeDecision, "");
          noticeDecision = args.decision;
          return;
        }
        const run = reopenedProject.runs.find(run => run.id === args.runId);
        assert.equal(run.reviewStatus, "pending");
        humanReviews.push(args);
        run.status = args.decision === "approved" ? "completed" : "changes_requested";
        run.reviewStatus = args.decision;
        run.errorMessage = null;
        return;
      }
      case "get_group_rules":
        assert.equal(args.groupId, groupRules.groupId);
        return groupRules;
      case "set_group_rules":
        assert.equal(args.input.groupId, groupRules.groupId);
        assert.equal(groupRules.canEdit, true);
        ruleSaves.push(args.input);
        reopenedProject.group.announcement = args.input.announcement;
        return groupRules = { ...args.input, canEdit: true, notice: "已保留自定义公告文件" };
      case "get_run_delivery":
        deliveryCalls.push(args.runId);
        if (args.runId === "delivery-a") return {
          runId: args.runId, elapsedMs: 1234, adapter: adapterEvidence, reported: reportedEvidence,
        };
        assert.equal(args.runId, "delivery-b");
        return { runId: args.runId, elapsedMs: null, adapter: noEvidence, reported: noEvidence };
      case "cancel_run":
        stoppedRuns.push(args.runId);
        interrupt(args.runId, "cancelled");
        return;
      case "get_message_channel_part":
        assert.equal(args.groupId, reopenedProject.group.id);
        if (args.channel === "thinking") {
          assert.equal(args.messageId, "source-reply-42");
          return { ...args, text: "示例过程记录" };
        }
        assert.equal(args.channel, "artifact");
        return { ...args, text: "工具日志：已读取项目目录" };
      case "get_run_phases":
        return [{ phase: "streaming", note: "开始流式输出", createdAt: 2 }];
      case "list_agent_git_actions": {
        assert.ok(gitOps, "No list request for a group without Git activity");
        assert.deepEqual(args, { groupId: reopenedProject.group.id });
        return gitOps;
      }
      case "decide_agent_git_action": {
        const { id, decision } = args;
        assert.deepEqual(args, { groupId: reopenedProject.group.id, id, decision });
        gitDecisions.push(args);
        if (!gitOps.canManage) throw new Error("管理权限已撤回");
        const item = gitOps.items.find(action => action.id === id);
        if (decision === "approve" || decision === "reject") {
          assert.equal(item.status, "awaitingApproval");
          assert.ok(item.approval);
          item.status = decision === "approve" ? "queued" : "rejected";
          item.reason = "";
          delete item.approval;
          return gitOps;
        }
        assert.equal(item.status, "failed");
        if (decision === "retry") {
          assert.ok(item.canRetry);
          item.status = "queued";
        } else {
          assert.equal(decision, "skip");
          item.status = "skipped";
        }
        item.reason = "";
        return gitOps;
      }
      case "queue_action": {
        const input = args.input;
        const queue = createdStates.get(input.groupId).queue;
        queueActions.push(input);
        if (input.action === "collab_retry" || input.action === "collab_end") {
          const card = createdStates.get(input.groupId).collaborations.find(c => c.runId === input.runId);
          assert.equal(card.direction, "outgoing");
          assert.equal(card.status, "manual");
          assert.equal(input.decisionId, card.decisionId);
          if (input.action === "collab_retry") card.attempt++;
          card.status = input.action === "collab_retry" ? "pending" : "ended";
          delete card.runId;
          delete card.requesterMemberId;
          delete card.decisionId;
        } else if (input.action === "continue_waiting") {
          assert.equal(input.warningId, queue.running.warningId);
          queue.running.warningId = null;
        } else if (input.action === "append") {
          queue.running.appended.push(input.instruction);
        } else if (input.action === "pause") {
          interrupt(input.runId, "interrupted");
        } else if (input.action === "resume") {
          const resumed = input.runId === "scene-active" ? "scene-resumed" : "resumed";
          projectRun(resumed);
          queue.pending = queue.pending.filter(item => item.runId !== input.runId);
          return resumed;
        } else if (["retry", "skip", "terminate", "revise_conflict", "allow_conflict", "cancel_conflict"].includes(input.action)) {
          queue.pending = queue.pending.filter(item => item.runId !== input.runId);
        } else if (input.action === "reorder") {
          queue.waiting = input.order.map(id => queue.waiting.find(item => item.runId === id));
        } else if (input.action === "edit") {
          queue.waiting.find(item => item.runId === input.runId).instruction = input.instruction;
        } else if (input.action === "clear") {
          queue.waiting = [];
        } else {
          const item = queue.waiting.find(item => item.runId === input.runId);
          queue.waiting = queue.waiting.filter(row => row !== item);
          if (input.action === "jump") queue.pending.push({ ...item, priority: true, error: "插队任务失败" });
        }
        return input.action === "retry" ? "retried" : null;
      }
      case "start_version_ask":
      case "cancel_version_ask":
      case "update_version_roadmap":
      case "approve_version_waves":
      case "pause_version":
      case "play_version": {
        assert.equal(versionBoard.canManage, true);
        assert.equal(args.versionId, versionBoard.activeVersionId);
        roadmapCalls.push({ name, args });
        const version = versionBoard.versions.find(v => v.id === args.versionId);
        if (name === "start_version_ask") {
          assert.equal(args.senderMemberId, "owner");
          assert.equal(version.status, "planning");
          version.status = "asking";
          versionBoard.clarification = { versionId: version.id, requesterMemberId: "owner", adminMemberId: "Claude Code",
            turns: [{ runId: "q1", question: "面向哪些用户？" }, { runId: "q2", question: "如何验证？" }] };
          return { version, runId: "q1" };
        }
        if (name === "cancel_version_ask") {
          versionBoard.clarification = null;
          version.status = "planning";
          return version;
        }
        if (name === "update_version_roadmap") {
          assert.equal(args.input.reviewedDraftRunId, versionBoard.clarification?.draft?.runId);
          assert.equal(args.input.requesterMemberId, "owner");
          if (failRoadmap) throw new Error("保存失败，请重试");
          const { what, who, how, oneLiner, name: title } = args.input;
          Object.assign(version, { what, who, how, oneLiner, name: title });
          const report = versionBoard.acceptance?.find(item => item.versionId === version.id);
          if (report) Object.assign(report, { status: "stale", reason: "路线图发生变化" });
          if (version.status === "asking") version.status = "planning";
          versionBoard.clarification = null;
          return version;
        }
        assert.equal(versionBoard.clarification, null);
        if (name === "approve_version_waves") {
          assert.equal(version.status, "planning");
          version.status = "ready";
          versionBoard.waves = [{ groupId: version.groupId, versionId: version.id, id: "ready-wave", idx: 1,
            title: "已批准的执行计划", status: "pending", phase: "assign", playState: "paused" }];
          return { version, waves: versionBoard.waves };
        }
        const wave = versionBoard.waves.find(w => w.status !== "done");
        assert.ok(wave);
        if (name === "pause_version") {
          assert.equal(wave.playState, "playing");
          Object.assign(wave, { status: "paused", playState: "paused" });
          return { ok: true };
        }
        assert.ok(["ready", "wave_running"].includes(version.status));
        assert.equal(wave.playState, "paused");
        assert.equal(args.senderMemberId, "owner");
        version.status = "wave_running";
        Object.assign(wave, { status: "running", playState: "playing" });
        versionBoard.waveProgress ??= [{ waveId: wave.id, stage: "plan", reason: "", runId: "wave1", tasks: [] }];
        return { status: "running", runId: "wave1", wave };
      }
      case "preview_version_git": {
        assert.equal(versionBoard.canManage && versionBoard.git.isGitRepo, true);
        assert.equal(args.versionId, versionBoard.activeVersionId);
        if (args.value === "missing") throw new Error("找不到对应的 Git 引用");
        const preview = { kind: args.kind, value: args.value, sha: commitSha, previewId: "nonce-" + gitCalls.length };
        gitCalls.push({ name, args, preview });
        return preview;
      }
      case "set_version_git": {
        assert.equal(versionBoard.canManage, true);
        assert.equal(args.versionId, versionBoard.activeVersionId);
        if (args.binding === null) {
          delete versionBoard.gitBindings[args.versionId];
        } else {
          assert.deepEqual(args.binding, gitCalls.at(-1).preview);
          const { kind, value, sha } = args.binding;
          versionBoard.gitBindings[args.versionId] = { kind, value, sha };
        }
        gitCalls.push({ name, args });
        return versionBoard.versions.find(v => v.id === args.versionId);
      }
      case "accept_version_suggestion": {
        assert.equal(versionBoard.canManage, true);
        assert.equal(versionBoard.activeVersionId, null);
        assert.deepEqual(args, { groupId: reopenedProject.group.id, runId: versionBoard.nextSuggestion.runId });
        versionActions.push({ name, args });
        const created = projectVersion("adopted", versionBoard.nextSuggestion.name);
        versionBoard.versions.unshift(created);
        versionBoard.activeVersionId = created.id;
        versionBoard.nextSuggestion = null;
        return created;
      }
      case "select_current_version": {
        assert.equal(versionBoard.canManage, true);
        assert.ok(versionBoard.conflictVersionIds.includes(args.versionId));
        versionActions.push({ name, args });
        versionBoard.conflictVersionIds = [];
        versionBoard.activeVersionId = args.versionId;
        return versionBoard.versions.find(v => v.id === args.versionId);
      }
      case "decide_version_acceptance": {
        if (args.versionId === "notice-version") {
          assert.equal(versionDecision, "");
          assert.deepEqual(args.input, { action: "reject", senderMemberId: "owner", reportId: "report-inbox", reason: "补充证据" });
          versionDecision = args.input.action;
          return { status: "rejected" };
        }
        assert.equal(versionBoard.canManage, true);
        assert.equal(args.versionId, versionBoard.activeVersionId);
        const version = versionBoard.versions.find(v => v.id === args.versionId);
        const current = versionBoard.acceptance?.find(row => row.versionId === version.id);
        assert.equal(args.input.senderMemberId, "owner");
        assert.equal(args.input.reportId, current?.reportId);
        acceptanceCalls.push(args);
        if (failAcceptance) throw new Error("预验收请求失败，请重试");
        const { action, reason } = args.input;
        if (action === "recheck") {
          assert.ok(!current || ["blocked", "rejected", "stale"].includes(current.status));
          const next = acceptanceRecord(version, "report-" + acceptanceCalls.length, "checking");
          versionBoard.acceptance = [...(versionBoard.acceptance ?? []).filter(r => r !== current), next];
          version.status = "awaiting_acceptance";
          return next;
        }
        assert.equal(current.status, "pending");
        current.decidedBy = "owner";
        if (action === "reject") {
          assert.ok(reason?.trim());
          current.reason = reason;
          current.status = "rejected";
        } else {
          assert.equal(action, "approve");
          current.status = "approved";
          version.status = "awaiting_release";
        }
        return current;
      }
      case "preview_git_release":
      case "confirm_git_release":
      case "recover_git_release": {
        const { versionId } = args;
        const current = versionBoard.versions.find(v => v.id === versionId);
        assert.equal(versionBoard.canManage, true);
        assert.equal(versionBoard.activeVersionId, versionId);
        assert.equal(current.status, "awaiting_release");
        assert.equal(versionBoard.acceptance.find(r => r.versionId === versionId).status, "approved");
        assert.ok(versionBoard.gitBindings[versionId]);
        publishCalls.push({ name, args });
        if (name === "preview_git_release") {
          const workspace = args.mode === "workspace";
          const commit = args.mode === "commit" || workspace;
          assert.deepEqual(args, { versionId, mode: workspace ? "workspace" : commit ? "commit" : "panel" });
          if (args.mode === "commit" && emptyStage) throw new Error("暂存区没有可提交的变更。");
          publishPreview = { versionId, mode: args.mode, previewId: "opaque-" + publishCalls.length,
            workspacePath: reopenedProject.group.workspacePath, branch: commit ? "stable/v1" : null, head: commit ? commitSha : null,
            ...(workspace ? { snapshotRef: badSnapshot ? "refs/heads/main" : snapshotRef } : {}),
            files: workspace ? snapshotPaths : commit ? stagedPaths : [], message: commit ? "publish " + current.name : "本次仅登记" };
          return publishPreview;
        }
        const receipts = versionBoard.gitReleases ??= {};
        if (name === "confirm_git_release") {
          assert.deepEqual(args, { versionId, previewId: publishPreview.previewId });
          const { mode, branch, snapshotRef: target } = publishPreview;
          publishPreview = undefined;
          const receipt = { versionId, mode, branch, commit: branch ? publishedSha : null, reason: "" };
          if (mode === "workspace") {
            assert.equal(target, snapshotRef);
            Object.assign(receipt, { snapshotRef: target, commit: snapshotSha });
            if (!receipts[versionId]) {
              receipts[versionId] = { ...receipt, status: "failed", reason: "工作区内容已变化，请重新预览。" };
              throw new Error("工作区已改变");
            }
          } else if (branch && versionId !== "new-4") {
            const failed = versionId === "new-2";
            const reason = failed ? "暂存内容已变动" : "本地写入结果待核对";
            receipts[versionId] = { ...receipt, status: failed ? "failed" : "pending", reason };
            throw new Error("发布确认失败");
          }
          receipts[versionId] = receipt;
        } else {
          assert.deepEqual(args, { versionId });
          assert.equal(receipts[versionId].status, "pending");
        }
        Object.assign(receipts[versionId], { status: "released", reason: "" });
        current.status = "released";
        versionBoard.activeVersionId = null;
        return current;
      }
      case "release_version": {
        assert.ok(!versionBoard.gitBindings?.[args.versionId]);
        assert.equal(versionBoard.activeVersionId, args.versionId);
        const current = versionBoard.versions.find(v => v.id === args.versionId);
        assert.equal(current.status, "awaiting_release");
        assert.equal(versionBoard.acceptance?.find(row => row.versionId === current.id)?.status, "approved");
        assert.ok(!args.gitTag);
        versionActions.push({ name, args });
        current.status = "released";
        versionBoard.activeVersionId = null;
        return current;
      }
      case "create_project_version": {
        assert.equal(versionBoard.canManage, true);
        assert.equal(versionBoard.activeVersionId, null);
        assert.equal(versionBoard.conflictVersionIds.length, 0);
        versionActions.push({ name, args });
        const created = projectVersion("manual", args.input.name);
        versionBoard.versions.unshift(created);
        versionBoard.activeVersionId = created.id;
        return created;
      }
      case "list_waiting_requests": {
        if (!reopenedProject || args.groupId !== reopenedProject.group.id || !privateRequests.length) return [];
        // Make accidental disclosure of a mixed response visible in either renderer.
        return [...privateRequests,
          { ...privateRequests[0], id: "foreign", groupId: "other", content: "另一个群的私有内容" },
          { ...privateRequests[0], id: "hidden", senderMemberId: "another", content: "其他人的私有内容" }];
      }
      case "save_waiting_request": {
        assert.equal(args.groupId, reopenedProject.group.id);
        assert.equal(versionBoard.activeVersionId, null);
        assert.equal(versionBoard.conflictVersionIds.length, 0);
        waitingCalls.push({ name, args });
        const entry = { ...args.input, id: "wait-" + waitingCalls.length, groupId: args.groupId, createdAt: 42,
          targetMemberIds: args.input.mentionMemberIds.length ? args.input.mentionMemberIds : ["Codex"] };
        privateRequests.push(entry);
        return entry;
      }
      case "remove_waiting_request":
      case "send_waiting_request": {
        waitingCalls.push({ name, args });
        const entry = privateRequests.find(req => req.groupId === args.groupId && req.id === args.id);
        assert.ok(entry);
        if (name === "send_waiting_request" && args.versionId !== versionBoard.activeVersionId) {
          throw new Error("当前版本已变更，请刷新后再确认。");
        }
        privateRequests.splice(privateRequests.indexOf(entry), 1);
        if (name === "remove_waiting_request") return null;
        const message = { ...entry, id: "waiting-sent", createdAt: 51, status: "completed" };
        reopenedProject.messages.push(message);
        return { message, runIds: ["first", "second"] };
      }
      case "send_message":
        if (reopenedProject && versionBoard && args.groupId === reopenedProject.group.id) {
          if (versionBoard.conflictVersionIds.length) throw new Error("当前项目存在多个未发布版本，请先选择一个当前版本。");
          if (!versionBoard.activeVersionId) throw new Error("当前项目没有活动版本，请先创建新版本，再发送需求。");
        }
        if (reopenedProject) {
          projectRequests.push(args);
          createdStates.get(args.groupId).queue?.waiting.push(queueItem("w4", args.content));
          createdStates.get(args.groupId).messages.push({
            id: "request-" + projectRequests.length, senderMemberId: args.senderMemberId,
            groupId: args.groupId, content: args.content, createdAt: projectRequests.length + 1, status: "completed",
          });
          return;
        }
        assert.deepEqual(args.mentionMemberIds, ["responder"]);
        assert.equal(args.senderMemberId, "owner");
        assert.equal(args.groupId, group.id);
        assert.equal(args.content, "@DeepSeek ChatBot 你好");
        return;
      case "get_version_board": return {
        versions: [], waves: [],
        git: { isGitRepo: false, headMatchesLatestTag: false, finishLastRound: false, tags: [], recentCommits: [] },
        ...(versionBoard && reopenedProject?.group.id === args.groupId ? versionBoard : {}),
      };
      case "list_goals": return goalRows.filter(goal => goal.groupId === args.groupId);
      case "create_goal": {
        goalActions.push({ name, args });
        const goal = { id: "goal" + goalRows.length, budget: noLimits, status: "draft", createdAt: 1, startedAt: null,
          rounds: [], stopReason: null, ...args.input };
        goalRows.unshift(goal);
        return goal;
      }
      case "decide_goal_change": {
        const { goalId, decisionId, decision } = args.input;
        const goal = goalRows.find(row => row.id === goalId);
        const brief = goal.brief;
        assert.equal(brief.proposal.decisionId, decisionId);
        goalActions.push({ name, args });
        const proposal = brief.proposal;
        delete brief.proposal;
        if (decision === "reject") return goal;
        assert.equal(decision, "apply");
        assert.ok(proposal.canApply);
        brief.history.push({ action: proposal.action, objective: goal.objective, plan: brief.plan,
          criteria: brief.criteria, constraints: brief.constraints, at: 12345 });
        goal.objective = proposal.objective ?? goal.objective;
        brief.plan = proposal.plan;
        brief.criteria = proposal.criteria ?? brief.criteria;
        brief.constraints = proposal.constraints ?? brief.constraints;
        goal.status = proposal.action === "abort" ? "aborted" : proposal.action === "resume" ? "active" : "paused";
        goal.acceptance = null;
        return goal;
      }
      case "start_goal":
      case "pause_goal":
      case "abort_goal":
      case "approve_goal":
      case "advance_goal":
      case "set_goal_auto_advance":
      case "decide_goal_acceptance": {
        if (name === "decide_goal_acceptance" && args.input.goalId === "notice-goal") {
          assert.equal(goalDecision, "");
          assert.equal(args.input.decisionId, "notice-evidence");
          goalDecision = args.input.decision;
          return { status: "completed" };
        }
        goalActions.push({ name, args });
        const goal = goalRows.find(row => row.id === (args.goalId ?? args.input?.goalId));
        assert.ok(goal);
        if (name === "start_goal" || name === "approve_goal") {
          Object.assign(goal, { status: "active", pauseReason: null, startedAt: 1 });
        } else if (name === "pause_goal") goal.status = "paused";
        else if (name === "abort_goal") goal.status = "aborted";
        else if (name === "set_goal_auto_advance") goal.autoAdvance = args.enabled;
        else if (name === "advance_goal") {
          assert.equal(goal.status, "active");
          assert.ok(!goal.inFlightRunId);
          goal.inFlightRunId = "in-flight";
        } else {
          assert.equal(goal.status, "awaiting_acceptance");
          assert.equal(goal.acceptance.decisionId, args.input.decisionId);
          if (args.input.decision === "accept") goal.status = "completed";
          else Object.assign(goal, { status: "paused", pauseReason: "本轮终验已退回" });
        }
        return goal;
      }
      case "get_preset_roles_command": return state.guideAccess === "project" ? availableRoles : [];
      case "create_server_dir":
        assert.deepEqual(args, { parent: "/workspace", name: "child" });
        return "/workspace/child";
      case "list_server_dir":
        if (args.path === "/workspace/child") return { path: args.path, parent: "/workspace", entries: [] };
        if (args.path === "/") return {
          path: "/", parent: null, entries: [{ name: "workspace", path: "/workspace", isDir: true }],
        };
        if (args.path !== "/workspace") throw new Error("工作目录不存在");
        return { path: "/workspace", parent: "/", entries: [] };
      case "plugin:event|listen": return 1;
      default: return {};
    }
  });
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async text => { window.copied = text; } } });
    window.inboxSignals = [];
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
    const callbacks = new Map();
    let nextCallback = 1;
    window.__TAURI_INTERNALS__ = {
      invoke(name, args) {
        if (name === "plugin:event|emit" && args.event === "inbox-signal") {
          window.inboxSignals.push(args.payload);
          return Promise.resolve();
        }
        if (name === "plugin:event|listen" && args.event === "chat-event") {
          window.emitChat = payload => callbacks.get(args.handler)({ payload });
        }
        return window.desktopInvoke(name, args);
      },
      transformCallback(callback) {
        const id = nextCallback++;
        callbacks.set(id, callback);
        return id;
      },
      unregisterCallback(id) { callbacks.delete(id); },
    };
  });
  await page.goto("http://desktop.test/");
  await page.locator("h1, .pv-root").first().waitFor();
  assert.equal(calls.includes("bootstrap"), false, "BR-002: desktop bootstrapped before local admin creation");
  await page.getByRole("heading", { name: "创建本地管理员" }).waitFor();
  assert.equal(await page.getByText("跳过初始化").count(), 0);
  await page.getByLabel("用户名").fill("alice");
  await page.getByLabel("设置密码").fill("test-local-passphrase");
  await page.getByLabel("确认密码").fill("test-wrong-passphrase");
  await page.getByRole("button", { name: "创建管理员" }).click();
  await page.getByRole("alert").waitFor();
  assert.equal(calls.includes("create_desktop_admin"), false);
  await page.getByLabel("确认密码").fill("test-local-passphrase");
  await page.getByRole("button", { name: "创建管理员" }).click();
  await page.getByText("Codex CLI", { exact: true }).waitFor();
  await page.getByText("未检测到", { exact: true }).waitFor();
  assert.equal(await page.getByRole("button", { name: "安装 Claude Code CLI" }).count(), 1, "缺少 CLI 时应提供安装入口");
  assert.equal(calls.filter(c => c === "create_desktop_admin").length, 1);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  const button = name => page.getByRole("button", { name, exact: true });
  await button("Codex CLI 登录指引").click();
  await button("复制命令").click();
  await page.getByText("登录命令已复制").waitFor();
  assert.equal(await page.evaluate(() => window.copied), "codex login");
  assert.equal(await page.getByText(/OHMYWORKPANEL_CODEX_NATIVE_AUTH/).count(), 0);
  assert.ok(await page.getByText(/原生登录/).isVisible());
  assert.equal(await page.getByText("已登录", { exact: true }).count(), 0);
  await button("安装 Claude Code CLI").click();
  await page.getByRole("alert").waitFor();
  await button("安装 Claude Code CLI").click();
  await button("Claude Code CLI 登录指引").click();
  await page.getByText("claude auth login").waitFor();
  assert.equal(calls.filter(c => c === "desktop_install_cli").length, 2);
  assert.equal(calls.filter(c => c === "desktop_environment").length, 2);
  assert.equal(await button("确认 Claude Code CLI 已登录").count(), 1, "BR-009: 安装后仍需用户确认登录");
  assert.equal(await page.getByText("已确认登录", { exact: true }).count(), 0);
  await button("确认 Claude Code CLI 已登录").click();
  const revoke = button("撤销 Claude Code CLI 登录确认");
  await revoke.waitFor();
  await page.reload();
  await revoke.click();
  await button("Claude Code CLI 登录指引").click();
  await button("确认 Claude Code CLI 已登录").click();
  await revoke.waitFor();
  assert.equal(calls.filter(c => c === "desktop_set_cli_confirmed").length, 3);
  await button("配置 API Key").click();
  await page.getByLabel("配置对象").selectOption("chatbot-deepseek");
  await page.getByLabel("API Key", { exact: true }).fill("synthetic-secret");
  await button("预览设置").click();
  await button("确认保存").waitFor();
  const endpointText = url => page.getByText(url, { exact: true });
  assert.equal(await endpointText(deepseekEndpoint).isVisible(), true, "BR-010: missing actual ChatBot key destination");
  assert.equal(await page.getByText(/synthetic-secret/).count(), 0);
  assert.equal(await button("完成初始化").isDisabled(), true);
  assert.equal(await button("跳过初始化").isEnabled(), true);
  await button("取消预览").click();
  await button("预览设置").waitFor();
  assert.ok(!calls.includes("desktop_confirm_config"));
  assert.ok(calls.includes("desktop_cancel_config"));

  async function previewManual(adapter) {
    await page.getByLabel("配置对象").selectOption(adapter);
    await page.getByLabel("API Key", { exact: true }).fill("synthetic-secret");
    await button("预览设置").click();
    await button("确认保存").waitFor();
    assert.equal(await page.getByText(/synthetic-secret/).count(), 0);
  }
  // An existing service address must be shown verbatim instead of a fixed provider hint.
  codexEndpoint = "https://gateway.invalid/services/codex/v1";
  await previewManual("codex");
  assert.ok(await endpointText(codexEndpoint).isVisible());
  assert.equal(await endpointText(defaultCodexEndpoint).count(), 0);
  assert.equal(await page.getByText(/18888/).count(), 0);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  await button("取消预览").click();
  // A missing destination must never get a client-side default or be sent for saving.
  codexEndpoint = null;
  await previewManual("codex");
  assert.ok(await button("确认保存").isDisabled());
  assert.ok(await button("取消预览").isEnabled());
  await button("取消预览").click();
  codexEndpoint = defaultCodexEndpoint;
  await previewManual("chatbot-opencode-go");
  assert.ok(await endpointText(opencodeEndpoint).isVisible());
  assert.equal(await endpointText(deepseekEndpoint).count(), 0);
  await button("取消预览").click();
  await button("预览设置").waitFor();
  assert.ok(!calls.includes("desktop_confirm_config"));
  assert.equal(codexKeySet, false);
  const upload = content => page.getByLabel("选择面板配置文件").setInputFiles({
    name: "panel.json", mimeType: "application/json", buffer: Buffer.from(content),
  });
  await upload("invalid");
  await page.getByRole("alert").waitFor();
  await upload(JSON.stringify({ schemaVersion: 1, codex: { model: "model-b" } }));
  await page.getByText(/Codex · model-b · 保留原密钥/).waitFor();
  assert.ok(await button("确认保存").isEnabled());
  assert.equal(await endpointText(defaultCodexEndpoint).count(), 0);
  assert.ok(!calls.includes("desktop_confirm_config"));
  await button("确认保存").click();
  await page.getByText("已保存到本地面板").waitFor();
  assert.equal(calls.filter(c => c === "desktop_confirm_config").length, 1);
  await revoke.waitFor();
  await page.setViewportSize({ width: 1200, height: 820 });
  failProbe = true;
  await page.reload();
  await page.getByRole("alert").waitFor();
  assert.equal(calls.includes("bootstrap"), false);
  failProbe = false;
  await page.getByRole("button", { name: "重新检测" }).click();
  await page.getByText("Codex CLI", { exact: true }).waitFor();
  await page.getByRole("button", { name: "完成初始化" }).click();
  const welcome = page.getByText("欢迎来到引导群", { exact: true });
  await welcome.waitFor();
  assert.ok(calls.indexOf("bootstrap") > calls.indexOf("finish_desktop_setup"));
  await page.getByText("引导群 · 未绑定工作目录").waitFor();
  const tutorial = page.getByRole("dialog", { name: "认识协作与委派" });
  async function demonstrate(input, first, reviewer) {
    const count = calls.filter(c => c === "send_message").length;
    assert.equal(await button("协作演示").count(), 1, "BR-020: the guide needs a delegation demo");
    await input.fill("保留用户草稿");
    await button("协作演示").click();
    await tutorial.waitFor();
    assert.match(await tutorial.innerText(), /按提及顺序/);
    assert.ok((await tutorial.innerText()).includes(reviewer));
    await button("管理员委派").click();
    assert.match(await tutorial.innerText(), /自主决定/);
    assert.match(await tutorial.innerText(), /汇总/);
    assert.ok(await button("填入问候草稿").isDisabled());
    await page.keyboard.press("Escape");
    await tutorial.waitFor({ state: "hidden" });
    assert.equal(await input.inputValue(), "保留用户草稿");
    await input.fill("");
    await button("协作演示").click();
    await button("填入问候草稿").click();
    await tutorial.waitFor({ state: "hidden" });
    assert.equal(await input.inputValue(), "@" + first + " 介绍一下你能做什么。");
    assert.equal(calls.filter(c => c === "send_message").length, count);
    await input.fill("");
  }
  await demonstrate(page.getByLabel("消息内容"), "Claude", "示例审查员");
  assert.equal(await page.locator(".addMember").count(), 0);
  assert.equal(await page.getByTitle("群设置").count(), 0);
  assert.equal(await page.getByText(/Claude/).count() > 0, true);
  await button("创建项目群").click();
  const dialog = page.getByRole("dialog");
  await dialog.waitFor();
  assert.equal(await dialog.getByLabel("群类型").inputValue(), "project");
  assert.equal(await dialog.getByRole("button", { name: "使用此目录" }).count(), 1,
    "BR-026: the desktop project form must offer a real directory picker");
  const formButton = name => dialog.getByRole("button", { name, exact: true });
  const submitProject = formButton("创建项目群");
  const admin = dialog.getByLabel("群管理员", { exact: true });
  const pathInput = dialog.getByLabel("工作目录绝对路径");
  await page.setViewportSize({ width: 390, height: 740 });
  await dialog.getByLabel("群名称").fill("手选团队");
  await formButton("Claude Code").click();
  assert.equal(await admin.inputValue(), "Claude Code");
  assert.ok(await submitProject.isDisabled(), "BR-026: an empty path must not submit");
  await dialog.getByRole("button", { name: "workspace", exact: true }).click();
  await formButton("使用此目录").click();
  await formButton("Claude Code").click();
  assert.ok(await submitProject.isDisabled(), "BR-030: an empty team must not submit");
  await formButton("Claude Code").click();
  await formButton("Codex").click();
  assert.equal(await admin.inputValue(), "Claude Code", "BR-031: preserve manual selection order");
  assert.ok(await submitProject.isEnabled());
  const newFolder = dialog.getByLabel("新建文件夹名称");
  await newFolder.fill("child");
  await newFolder.press("Enter");
  await dialog.getByRole("status").getByText("/workspace/child", { exact: true }).waitFor();
  assert.equal(calls.filter(c => c === "create_server_dir").length, 1);
  assert.ok(!calls.includes("create_group"), "Adding a folder must not submit the project");
  await pathInput.fill(".");
  await formButton("打开").click();
  await dialog.getByRole("alert").waitFor();
  await pathInput.fill("/does-not-exist");
  await formButton("打开").click();
  await dialog.getByText("工作目录不存在", { exact: true }).waitFor();
  assert.ok(await submitProject.isDisabled(), "A new invalid path must clear the previous selection");
  await pathInput.fill("/workspace");
  await formButton("打开").click();
  await dialog.getByRole("status").waitFor();
  assert.ok(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth), "390px modal overflow");
  assert.ok(calls.includes("get_preset_roles_command"));
  assert.ok(!calls.includes("create_group"));
  await submitProject.click();
  await dialog.waitFor({ state: "hidden" });
  await page.getByRole("heading", { name: /手选团队/ }).waitFor();
  assert.equal(await button("协作演示").count(), 0);
  assert.deepEqual(createdGroups, [{
    name: "手选团队", groupKind: "project", workspacePath: "/workspace", ownerName: "alice",
    presetRoles: ["Claude Code", "Codex"],
  }]);
  assert.ok(!calls.includes("send_message"), "BR-032: creating a project should not send a message");
  await page.setViewportSize({ width: 1200, height: 820 });
  calls.length = 0;
  availableRoles = [];
  await page.reload();
  await welcome.waitFor();
  assert.ok(!calls.includes("desktop_environment"));
  await button("创建项目群").click();
  await dialog.getByText(/暂无可用的 CLI Agent/).waitFor();
  assert.ok(await formButton("应用全员模板").isDisabled());
  assert.ok(await submitProject.isDisabled());
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  availableRoles = roles;
  // Hold the next real IPC response in the renderer. Release explicitly instead of timing the network.
  const holdResponse = (command, id) => page.evaluate(([command, id]) => {
    const tauri = window.__TAURI_INTERNALS__;
    const invoke = tauri.invoke;
    tauri.invoke = async (name, args) => {
      if (name !== command || (id !== undefined && (args.groupId ?? args.runId ?? args.versionId ?? args.input?.decisionId) !== id)) return invoke(name, args);
      tauri.invoke = invoke;
      const response = await invoke(name, args);
      return new Promise(resolve => {
        window.releaseResponse = () => {
          delete window.releaseResponse;
          resolve(response);
        };
      });
    };
  }, [command, id]);
  const holdNextGroupState = id => holdResponse("get_group_state", id);
  const waitForHeldResponse = () => page.waitForFunction(() => typeof window.releaseResponse === "function");
  const releaseResponse = () => page.evaluate(async () => {
    window.releaseResponse();
    // Allow the resumed invoke and React commit to run before inspecting the selected group.
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  });
  // Simulate another desktop installation, skipping after a failed environment probe.
  calls.length = 0;
  confirmedClis = [];
  state = { step: "environment", username: "alice" };
  failProbe = true;
  await page.reload();
  await page.getByRole("alert").waitFor();
  await page.getByRole("button", { name: "跳过初始化" }).click();
  await page.getByRole("heading", { name: "工作台暂无可用成员" }).waitFor();
  assert.equal(state.step, "ready");
  assert.ok(!calls.includes("bootstrap") && !calls.includes("get_group_state"));
  assert.equal(await page.getByTitle("创建群").count(), 0);
  failProbe = false;
  // BR-012. Block the IPC response instead of timing a real probe or installer.
  const skipStage = async (pending = false) => {
    const before = calls.filter(c => c === "finish_desktop_setup").length;
    if (pending) await waitForHeldResponse();
    await button("跳过初始化").click();
    const empty = page.getByRole("heading", { name: "工作台暂无可用成员" });
    await empty.waitFor();
    if (pending) await releaseResponse();
    assert.equal(await empty.isVisible(), true);
    assert.equal(state.guideAccess, "empty");
    assert.equal(calls.filter(c => c === "finish_desktop_setup").length, before + 1);
    assert.ok(!calls.some(c => ["desktop_confirm_config", "desktop_set_cli_confirmed", "bootstrap", "get_group_state", "create_group"].includes(c)));
    assert.ok(await button("继续配置").isEnabled());
  };
  installed = false;
  await holdResponse("desktop_environment");
  await button("继续配置").click();
  await skipStage(true);
  await button("继续配置").click();
  await button("安装 Claude Code CLI").click();
  await page.getByRole("alert").waitFor();
  await holdResponse("desktop_install_cli");
  await button("安装 Claude Code CLI").click();
  await page.getByText("跳过初始化不会取消已经启动的安装。").waitFor();
  await skipStage(true);
  await button("继续配置").click();
  await button("Claude Code CLI 登录指引").click();
  await button("确认 Claude Code CLI 已登录").waitFor();
  await skipStage();
  await button("继续配置").click();
  await button("配置 API Key").click();
  await page.getByLabel("API Key", { exact: true }).fill("unsaved-fixture");
  await skipStage();
  await button("继续配置").click();
  await upload(JSON.stringify({ schemaVersion: 1, codex: { model: "skipped-model" } }));
  await page.getByText(/Codex · skipped-model/).waitFor();
  const cancelledBefore = calls.filter(c => c === "desktop_cancel_config").length;
  await skipStage();
  assert.equal(calls.filter(c => c === "desktop_cancel_config").length, cancelledBefore + 1);
  const resumedBeforeChat = calls.filter(c => c === "desktop_resume_setup").length;
  assert.equal(resumedBeforeChat, 5);
  await button("继续配置").click();
  await button("配置 API Key").click();
  await page.getByLabel("配置对象").selectOption("chatbot-deepseek");
  await page.getByLabel("API Key", { exact: true }).fill("synthetic-secret");
  await button("预览设置").click();
  const countProbes = () => calls.filter(c => c === "desktop_environment").length;
  const beforeSave = countProbes();
  await button("确认保存").click();
  await page.getByText("已保存到本地面板").waitFor();
  await button("完成初始化").click();
  await welcome.waitFor();
  await demonstrate(page.getByLabel("消息内容"), "DeepSeek ChatBot", "示例审查员");
  await page.getByText("保留上次输出", { exact: true }).waitFor();
  assert.equal(await button("重试中断任务").count(), 1, "BR-086: interrupted chat needs a manual recovery action");
  await button("重试中断任务").click();
  await button("取消重试").click();
  assert.equal(calls.includes("retry_run"), false);
  await button("重试中断任务").click();
  await button("确认新建执行").click();
  await button("确认新建执行").waitFor({ state: "hidden" });
  assert.equal(calls.filter(c => c === "retry_run").length, 1);
  await page.getByText("保留上次输出", { exact: true }).waitFor();
  assert.equal(countProbes(), beforeSave + 1, "Manual save must trigger a fresh probe");
  assert.equal(await button("创建项目群").count(), 0);
  await page.getByTitle("创建群").click();
  assert.equal(await page.getByLabel("群类型").inputValue(), "chat");
  assert.equal(await page.locator('option[value="project"]').count(), 0);
  assert.equal(await pathInput.count(), 0);
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  await page.getByTitle("提及成员").click();
  await button("@DeepSeek ChatBot").click();
  const draft = page.getByLabel("消息内容");
  assert.equal(await draft.inputValue(), "@DeepSeek ChatBot ");
  await draft.pressSequentially("你好");
  await draft.press("Enter");
  await page.waitForFunction(() => document.querySelector(".composer textarea")?.value === "");
  assert.equal(calls.filter(c => c === "send_message").length, 1);
  await button("继续配置").click();
  await upload(JSON.stringify({ schemaVersion: 1, codex: {
    apiKey: "synthetic-codex", baseUrl: "https://ignored.invalid",
  } }));
  await endpointText(defaultCodexEndpoint).waitFor();
  assert.equal(await page.getByText(/ignored\.invalid|synthetic-codex|18888/).count(), 0);
  assert.equal(codexKeySet, false);
  await button("确认保存").click();
  await page.getByText("已配面板密钥", { exact: true }).waitFor();
  await button("完成初始化").click();
  await welcome.waitFor();
  await button("创建项目群").waitFor();
  await demonstrate(page.getByLabel("消息内容"), "Codex", "Claude Code");
  assert.equal(calls.filter(c => c === "desktop_resume_setup").length, resumedBeforeChat + 2);
  assert.ok(!calls.includes("create_group"));

  // The legacy layout must not expose member edits or archival in the guide either.
  codexKeySet = false;
  await page.setViewportSize({ width: 1800, height: 980 });
  await page.goto("http://desktop.test/?design=legacy");
  await page.getByText("引导群成员", { exact: true }).waitFor();
  await demonstrate(page.locator(".wp-composer textarea"), "Claude", "示例审查员");
  assert.equal(await page.getByTitle("归档群组").count(), 0);
  assert.equal(await page.locator(".add-member-button").count(), 0);

  // Use the same workspace in a second project and choose another administrator.
  const sent = calls.filter(name => name === "send_message").length;
  await button("新建群聊").click();
  await dialog.getByLabel("群名称").fill("模板团队");
  await dialog.getByRole("button", { name: "workspace", exact: true }).waitFor();
  await pathInput.fill("/workspace");
  await pathInput.press("Enter");
  await dialog.getByRole("status").waitFor();
  await formButton("应用全员模板").click();
  assert.equal(await admin.inputValue(), "Codex");
  assert.deepEqual(await admin.locator("option").allTextContents(), ["Codex", "Claude Code"]);
  await admin.selectOption("Claude Code");
  assert.equal(await admin.inputValue(), "Claude Code");
  assert.equal(createdGroups.length, 1);
  await submitProject.click();
  await dialog.waitFor({ state: "hidden" });
  assert.deepEqual(createdGroups[1], {
    name: "模板团队", groupKind: "project", workspacePath: "/workspace", ownerName: "alice",
    presetRoles: ["Claude Code", "Codex"],
  });
  await button("新建群聊").click();
  await dialog.getByLabel("群类型").selectOption("chat");
  await dialog.getByLabel("群名称").fill("聊天测试");
  await formButton("创建聊天群").click();
  await dialog.waitFor({ state: "hidden" });
  assert.equal(createdGroups.length, 3);
  assert.equal(createdGroups[2].groupKind, "chat");
  assert.equal(createdGroups[2].workspacePath, "");
  assert.equal(createdGroups[2].presetRoles, undefined);
  assert.equal(calls.filter(name => name === "send_message").length, sent);

  // BR-034–BR-050: use a completed reply fixture without running any Agent.
  state = { step: "ready", username: null };
  reopenedProject = createdStates.get("group-2");
  const sourceId = "source-reply-42";
  const destination = createdStates.get("group-1");
  for (const legacy of [false, true]) {
    reopenedProject.messages = [{
      id: sourceId, groupId: reopenedProject.group.id, senderMemberId: "Codex",
      content: "已核对 @Codex 的结果\n\n**示例**\n```ts\nconst x = '<tag>';\n```",
      hasThinking: true, createdAt: 1, status: "completed",
    }];
    const start = projectRequests.length;
    updateCandidate = legacy ? "9.1.1" : "9.1.0";
    const updateCalls = calls.length;
    await page.setViewportSize(legacy ? { width: 1800, height: 980 } : { width: 390, height: 740 });
    await page.goto("http://desktop.test/" + (legacy ? "?design=legacy" : ""));
    const composer = legacy ? page.locator(".wp-composer textarea") : draft;
    const bubbles = page.locator(legacy ? ".wp-bub" : ".bubble");
    await bubbles.filter({ hasText: "已核对" }).waitFor();
    assert.equal(await page.getByRole("button", { name: /扩展|按住说话|麦克风|朗读/ }).count(), 0);
    const updateDialog = page.getByRole("dialog", { name: "发现新版本" });
    await updateDialog.getByText("下载来源 · https://updates.invalid").waitFor();
    await updateDialog.getByText(updateCandidate, { exact: true }).waitFor({ timeout: 10000 });
    await updateDialog.getByRole("button", { name: legacy ? "稍后" : "忽略此版本" }).click();
    await updateDialog.waitFor({ state: "detached" });
    assert.equal(await page.evaluate(() => localStorage.getItem("updateIgnored")), "9.1.0");
    assert.ok(calls.slice(updateCalls).includes("check_for_update"));
    assert.ok(!calls.slice(updateCalls).some(name => ["download_update", "exit_and_install"].includes(name)));
    // Exercise user confirmation and a rejected handoff without any host installer.
    updateCandidate = legacy ? "9.2.1" : "9.2.0";
    const offset = installCalls.length;
    await page.reload();
    await updateDialog.getByText(updateCandidate, { exact: true }).waitFor({ timeout: 10000 });
    await checkBoundaries(updateDialog);
    await updateDialog.getByText("查看 SHA-256").click();
    const digest = "f".repeat(64);
    await updateDialog.getByText(digest, { exact: true }).waitFor();
    assert.equal(installCalls.length, offset);
    await holdResponse("download_update");
    await updateDialog.getByRole("button", { name: "确认更新" }).click();
    await waitForHeldResponse();
    const busy = updateDialog.getByRole("button", { name: "正在更新…" });
    assert.ok(await busy.isDisabled());
    await busy.evaluate(button => button.click());
    assert.deepEqual(installCalls.slice(offset), [
      { name: "download_update", args: { url: "https://updates.invalid/setup.exe", expectedSha256: digest } },
    ]);
    await releaseResponse();
    await updateDialog.getByRole("alert").waitFor();
    assert.deepEqual(installCalls.slice(offset + 1), [
      { name: "exit_and_install", args: { installerPath: "isolated-package.exe" } },
    ]);
    assert.ok(await updateDialog.getByRole("button", { name: "确认更新" }).isDisabled());
    await updateDialog.getByRole("button", { name: "稍后" }).click();
    await updateDialog.waitFor({ state: "detached" });
    console.log("Update handoff OK", legacy ? "legacy" : "default");
    updateCandidate = undefined;
    // BR-373. Preference and effective palette are independent.
    const expectPalette = mode => page.locator('html[data-theme="' + mode + '"]').waitFor();
    if (!legacy) {
      await page.setViewportSize({ width: 1800, height: 980 });
      await page.getByTitle("设置", { exact: true }).first().click();
      const choices = page.getByRole("group", { name: "切换界面主题" });
      await choices.waitFor();
      await checkBoundaries(page);
      await choices.getByRole("button", { name: "跟随系统" }).click();
      assert.equal(await choices.getByRole("button").count(), 3);
      await page.emulateMedia({ colorScheme: "dark" });
      await expectPalette("noir");
      await page.emulateMedia({ colorScheme: "light" });
      await expectPalette("atlas");
      await choices.getByRole("button", { name: "深色" }).click();
      await expectPalette("noir");
      await page.getByRole("combobox", { name: "字号", exact: true }).selectOption("large");
      await page.getByRole("combobox", { name: "界面密度", exact: true }).selectOption("compact");
      await page.getByRole("radio", { name: /Ctrl\/⌘/ }).check();
      await page.reload();
      await bubbles.filter({ hasText: "已核对" }).waitFor();
      await page.setViewportSize({ width: 390, height: 740 });
    }
    await expectPalette("noir");
    assert.equal(await page.evaluate(() => localStorage.getItem("ohmyworkpanel_theme")), "dark");
    // BR-376–377. Verify actual grid geometry, not just the stored number.
    await page.setViewportSize({ width: 1800, height: 980 });
    const sidebar = page.locator(legacy ? ".wp-left" : ".pv-root .sidebar");
    const grip = sidebar.getByRole("separator", { name: "群列表宽度" });
    const leftWidth = () => sidebar.evaluate(el => Math.round(el.getBoundingClientRect().width));
    assert.equal(await grip.count(), 1, "The visible group list must be resizable");
    if (!legacy) {
      const before = await leftWidth();
      const bounds = await grip.boundingBox();
      assert.ok(bounds);
      const x = bounds.x + bounds.width / 2;
      const y = bounds.y + bounds.height / 2;
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x + 40, y, { steps: 5 });
      await page.mouse.up();
      assert.equal(await leftWidth(), before + 40);
      await grip.press("ArrowRight");
      assert.equal(await leftWidth(), before + 50);
      await page.getByRole("button", { name: "收起群列表", exact: true }).click();
      await page.reload();
      await page.getByRole("button", { name: "展开群列表", exact: true }).click();
      await grip.waitFor();
      assert.equal(await leftWidth(), before + 50);
      await page.setViewportSize({ width: 390, height: 740 });
      await page.getByTitle("打开群列表").click();
      await sidebar.waitFor();
      await page.keyboard.press("Escape");
      await sidebar.waitFor({ state: "hidden" });
    } else {
      assert.equal(await leftWidth(), 282);
      await grip.press("ArrowLeft");
      assert.equal(await leftWidth(), 272);
    }
    const sampleBubble = bubbles.filter({ hasText: "已核对" }).first();
    assert.equal(await sampleBubble.evaluate(el => getComputedStyle(el).fontSize), "18px");
    assert.equal(await composer.evaluate(el => getComputedStyle(el).fontSize), "18px");
    assert.equal(await sampleBubble.evaluate(el =>
      getComputedStyle(el.closest(".wp-row, .message")).marginBottom), "8px");
    if (!legacy) {
      const before = projectRequests.length;
      await composer.fill("line");
      await composer.press("Enter");
      assert.equal(await composer.inputValue(), "line\n");
      await composer.fill("/market");
      await composer.press("Control+Enter");
      await page.getByText("该命令已停用。", { exact: false }).first().waitFor();
      assert.equal(projectRequests.length, before);
      await page.setViewportSize({ width: 1800, height: 980 });
      await page.getByTitle("设置", { exact: true }).first().click();
      await page.getByRole("radio", { name: /^Enter 发送/ }).check();
      await page.reload();
      await sampleBubble.waitFor();
      await page.setViewportSize({ width: 390, height: 740 });
    }
    // BR-379–380. Neither opening a conversation nor a reload fetches hidden parts.
    assert.equal(calls.slice(updateCalls).filter(n => n === "get_message_channel_part").length, 0);
    assert.equal(await sampleBubble.locator("strong").filter({ hasText: "示例" }).count(), 1);
    assert.equal(await sampleBubble.locator("pre.md-code code").textContent(), "const x = '<tag>';");
    assert.equal(await sampleBubble.locator("pre .md-keyword").textContent(), "const");
    const processPart = sampleBubble.locator("details.part-thinking");
    assert.equal(await processPart.evaluate(el => el.open), false);
    await processPart.locator("summary").click();
    await processPart.getByText("示例过程记录", { exact: true }).waitFor();
    assert.equal(calls.slice(updateCalls).filter(n => n === "get_message_channel_part").length, 1);
    await processPart.locator("summary").click();
    assert.equal(await processPart.evaluate(el => el.open), false);
    // BR-309. A stale command must not be forwarded to the general chat
    // transport. Exercise both layouts before the ordinary mention flow.
    const beforeRetired = calls.length;
    await composer.fill("/market");
    await composer.press("Enter");
    await page.getByText("该命令已停用。", { exact: false }).first().waitFor();
    assert.ok(!calls.slice(beforeRetired).some(name => name === "send_message" || name.includes("marketing_campaign")));
    await composer.fill("");
    // BR-215: group access, including queue management, never grants global logs.
    if (!legacy) await page.setViewportSize({ width: 1800, height: 980 });
    fixtureRead = false;
    noticeDecision = "";
    goalDecision = "";
    versionDecision = "";
    await page.getByRole("button", { name: "通知中心", exact: true }).click();
    const notices = page.getByRole("dialog", { name: "通知中心" });
    const resources = notices.getByRole("region", { name: "平台资源告警" });
    const alarm = resources.getByRole("listitem").filter({ hasText: "Token已达到提醒阈值" });
    await alarm.locator("summary").click();
    await alarm.getByText("Token 数量阈值为 1000", { exact: true }).waitFor();
    await alarm.getByRole("button", { name: "标记告警已读" }).click();
    await resources.getByText("平台资源告警 · 1 条未读").waitFor();
    await notices.getByText("任务已完成", { exact: true }).waitFor();
    await notices.getByText("离线项目 · 消息 mentioned-message", { exact: true }).waitFor();
    await notices.getByRole("button", { name: "查看运行" }).click();
    await notices.getByText("这次运行的公开答复", { exact: true }).waitFor();
    await notices.getByRole("button", { name: "返回通知列表" }).click();
    await notices.getByText("任务失败，CLI 登录已过期", { exact: true }).waitFor();
    await notices.getByRole("button", { name: "查看登录提示" }).click();
    await notices.getByText("请联系运行主机的管理员，确认对应 CLI 已重新登录。").waitFor();
    await notices.getByText("login-run", { exact: true }).waitFor();
    await notices.getByRole("button", { name: "返回通知列表" }).click();
    await notices.getByRole("button", { name: "查看问题" }).click();
    await notices.getByText("哪些平台需要支持？", { exact: true }).waitFor();
    assert.equal(await notices.getByRole("button", { name: "批准" }).count(), 0);
    await notices.getByRole("button", { name: "返回通知列表" }).click();
    await notices.getByRole("button", { name: "查看审批" }).click();
    await notices.getByRole("button", { name: "批准", exact: true }).click();
    await notices.getByRole("button", { name: "取消", exact: true }).click();
    assert.equal(noticeDecision, "");
    await notices.getByRole("button", { name: "拒绝", exact: true }).click();
    await notices.getByRole("button", { name: "确认拒绝", exact: true }).click();
    await notices.getByText("审批决定已提交。", { exact: true }).waitFor();
    assert.equal(noticeDecision, "rejected");
    await notices.getByRole("button", { name: "查看目标" }).click();
    await notices.getByText("目标证据已准备", { exact: true }).waitFor();
    await notices.getByRole("button", { name: "批准", exact: true }).click();
    await notices.getByText("通过后目标将完成。").waitFor();
    await notices.getByRole("button", { name: "确认批准" }).click();
    await notices.getByText("审批决定已提交。", { exact: true }).waitFor();
    assert.equal(goalDecision, "accept");
    await notices.getByRole("button", { name: "查看版本" }).click();
    await notices.getByText("版本交付报告 · 版本通知验收", { exact: true }).waitFor();
    await notices.getByRole("button", { name: "批准", exact: true }).click();
    await notices.getByText("通过终验后仍需手动发布。").waitFor();
    await notices.getByRole("button", { name: "取消", exact: true }).click();
    await notices.getByRole("button", { name: "拒绝", exact: true }).click();
    const rejectVersion = notices.getByRole("button", { name: "确认拒绝", exact: true });
    assert.ok(await rejectVersion.isDisabled());
    await notices.getByLabel("驳回原因").fill("  补充证据 ");
    await rejectVersion.click();
    await notices.getByText("审批决定已提交。", { exact: true }).waitFor();
    assert.equal(versionDecision, "reject");
    await notices.getByRole("button", { name: "标为已读" }).click();
    await notices.getByRole("listitem").filter({ hasText: "notification-task" }).getByText("已读", { exact: true }).waitFor();
    assert.equal(await notices.getByRole("button", { name: /重试/ }).count(), 0);
    const before = await page.evaluate(() => window.inboxSignals.length);
    extraNotice = legacy ? "signal-legacy" : "signal-preview";
    await notices.getByRole("button", { name: "刷新通知" }).click();
    await notices.getByText("离线项目 · 运行 " + extraNotice, { exact: true }).waitFor();
    assert.deepEqual(await page.evaluate(index => window.inboxSignals.slice(index), before), [null]);
    extraNotice = undefined;
    await page.setViewportSize({ width: 390, height: 844 });
    if (legacy) await page.locator('main.app-shell[data-left="rail"]').waitFor();
    assert.ok(await notices.evaluate(node => node.scrollWidth <= node.clientWidth + 1));
    await page.setViewportSize({ width: 1800, height: 980 });
    await notices.getByRole("button", { name: "关闭弹窗" }).click();
    // The narrow drawer must not overwrite the user's wide-layout choice.
    if (legacy) {
      await page.locator('main.app-shell[data-left="open"]').waitFor();
      await page.keyboard.press("Control+1");
      await page.locator('main.app-shell[data-left="rail"]').waitFor();
      await page.keyboard.press("Control+1");
      await page.locator('main.app-shell[data-left="open"]').waitFor();
    }
    const traceCheckpoint = calls.length;
    const platformLogs = legacy ? page.locator(".sidebar-link").filter({ hasText: "可观测" }) : page.getByTitle("可观测", { exact: true });
    await platformLogs.click();
    await page.getByText("全局日志样本", { exact: true }).waitFor();
    const logs = page.getByRole("region", { name: "平台日志" });
    await button("导出筛选结果").click();
    await logs.getByText("已取消导出。").waitFor();
    await logs.getByLabel("搜索日志").fill("empty-filter");
    await button("查询日志").click();
    await logs.getByText("没有匹配的日志。").waitFor();
    await button("重置筛选").click();
    await logs.getByText("全局日志样本", { exact: true }).waitFor();
    await page.setViewportSize({ width: 390, height: 844 });
    assert.ok(await logs.evaluate(el => el.scrollWidth <= el.clientWidth + 1));
    await page.setViewportSize({ width: 1800, height: 980 });
    if (legacy) await button("指标").click();
    const monitor = page.getByRole("region", { name: "全局任务监控" });
    const alerts = monitor.getByRole("region", { name: "监控告警" });
    await alerts.getByText("Token、估算费用已达到提醒阈值").waitFor();
    await button("查看和修改阈值").click();
    await alerts.getByLabel("估算费用（美元）").fill("0.0000001");
    assert.ok(await button("保存阈值").isDisabled());
    await alerts.getByLabel("估算费用（美元）").fill("0.000001");
    assert.ok(await button("保存阈值").isEnabled());
    await alerts.getByRole("button", { name: "取消修改" }).click();
    const runtime = monitor.getByRole("region", { name: "执行环境" });
    for (const label of ["本机单用户", "4 名成员，1 名受阻", "默认位置未检测到", "已检测到文件"]) {
      await runtime.getByText(label, { exact: true }).waitFor();
    }
    const host = monitor.getByRole("region", { name: "面板主机" });
    for (const label of ["12.5%", "75.0%", "未提供", "0 B/s", "2.0 KiB/s"]) {
      await host.getByText(label, { exact: true }).waitFor();
    }
    await button("查询统计").click();
    await monitor.getByText("66.7%", { exact: true }).waitFor();
    await monitor.getByText("78 ms", { exact: true }).waitFor();
    await monitor.getByText("0.001234", { exact: true }).waitFor();
    await monitor.getByText("2 次费用不完整").waitFor();
    await monitor.getByLabel("统计维度").selectOption("task");
    await monitor.getByLabel("统计时段").selectOption("custom");
    await monitor.getByLabel("开始日期").fill("2026-03-03");
    await monitor.getByLabel("结束日期").fill("2026-03-02");
    assert.ok(await button("查询统计").isDisabled());
    await monitor.getByLabel("结束日期").fill("2026-03-03");
    await button("查询统计").click();
    await monitor.locator("summary").filter({ hasText: "monitored-run" }).click();
    await monitor.locator("details").getByText("3 次用量未知").waitFor();
    assert.ok(!calls.slice(traceCheckpoint).includes("monitor_trace"));
    await button("查看执行链").click();
    const trace = monitor.getByRole("region", { name: "任务执行链" });
    await trace.getByText("重试来源 · previous-run").waitFor();
    await trace.getByText(/输出中 · /).waitFor();
    await trace.getByText("父运行 · earlier-request").waitFor();
    assert.equal(calls.slice(traceCheckpoint).filter(name => name === "monitor_trace").length, 1);
    await page.setViewportSize({ width: 390, height: 844 });
    assert.ok(await monitor.evaluate(el => el.scrollWidth <= el.clientWidth + 1));
    await page.setViewportSize({ width: 1800, height: 980 });
    const logsCheckpoint = calls.length;
    const logsOwner = reopenedProject.members.find(m => m.id === reopenedProject.group.ownerMemberId);
    const ownerAccount = logsOwner.authUserId;
    logsOwner.authUserId = "guest";
    await page.evaluate(() => globalThis.localStorage.setItem("ohmyworkpanel_auth_user",
      JSON.stringify({ userId: "guest", username: "受邀成员", isAdmin: false })));
    await page.reload();
    await bubbles.filter({ hasText: "已核对" }).waitFor();
    await button("项目知识").click();
    await page.getByRole("region", { name: "项目知识" }).getByText("离线部署", { exact: true }).waitFor();
    if (legacy) {
      await platformLogs.click();
      await page.getByRole("navigation", { name: "可观测分区" }).waitFor();
      assert.equal(await button("日志").count(), 0);
      assert.equal(await button("经验").count(), 1);
    } else {
      assert.equal(await platformLogs.count(), 0, "BR-215: members cannot open platform logs");
      assert.equal(await page.locator(".sideLink").filter({ hasText: "日志" }).count(), 0);
    }
    assert.doesNotMatch(await page.locator("body").innerText(), /全局日志样本|清空所有日志|刷新日志/);
    assert.deepEqual(calls.slice(logsCheckpoint).filter(cmd => /^((list|count|clear|search|export)_logs|monitor_trace|platform_report|host_metrics|runtime_metrics|monitor_alerts|save_monitor_limits)$/.test(cmd)), []);
    logsOwner.authUserId = ownerAccount;
    await page.evaluate(() => globalThis.localStorage.removeItem("ohmyworkpanel_auth_user"));
    if (!legacy) await page.setViewportSize({ width: 390, height: 740 });
    await page.reload();
    await bubbles.filter({ hasText: "已核对" }).waitFor();
    for (const longer of [true, false]) {
      // BR-035. A roster refresh can replace a selected worker before submission.
      const original = reopenedProject.members.find(m => m.id === "Claude Code");
      const sameName = "@Claude Code review the request";
      await composer.fill(sameName);
      if (legacy) {
        await page.waitForFunction(id => localStorage.getItem("lp.composer." + id)?.includes("review the request"), reopenedProject.group.id);
      }
      original.id = "replacement-id";
      if (longer) original.displayName = "Claude Code review";
      const changed = { ...reopenedProject.messages[0], id: "changed", content: "名单已经刷新", createdAt: 2 };
      reopenedProject.messages.push(changed);
      if (legacy) await page.reload();
      else await page.evaluate(id => window.emitChat({ groupId: id, kind: "refresh" }), reopenedProject.group.id);
      await bubbles.filter({ hasText: changed.content }).waitFor();
      await page.waitForFunction(() => document.querySelector(".wp-composer textarea, .composer textarea")?.value === "@Claude Code review the request");
      const edited = longer ? sameName + " today" : sameName;
      if (longer) await composer.fill(edited);
      await composer.press("Enter");
      await page.waitForFunction(() => document.body.innerText.includes("请删除原提及") ||
        document.querySelector(".wp-composer textarea, .composer textarea")?.value === "");
      assert.equal(projectRequests.length, start, "BR-035: a replacement worker must not receive an earlier draft");
      assert.equal(await composer.inputValue(), edited);
      await page.getByText(/请删除原提及/).first().waitFor();
      await composer.fill("");
      original.id = "Claude Code";
      original.displayName = "Claude Code";
      reopenedProject.messages.pop();
      if (longer) {
        if (legacy) await page.waitForFunction(id => !localStorage.getItem("lp.composer." + id), reopenedProject.group.id);
        await page.reload();
        await bubbles.filter({ hasText: "已核对" }).waitFor();
      }
    }
    // BR-294. Reject a mixed request as one unit, even when the first
    // target is ready. Restoring availability must not replay the draft.
    const unavailable = reopenedProject.members.find(m => m.id === "Codex");
    const previousStatus = unavailable.runtimeStatus;
    unavailable.runtimeStatus = "unavailable";
    await page.reload();
    await bubbles.filter({ hasText: "已核对" }).waitFor();
    const blockedDraft = "@Claude Code @Codex blocked-probe";
    await composer.fill(blockedDraft);
    await composer.press("Enter");
    await page.getByText(/不可用/).filter({ hasText: /重新检测/ }).first().waitFor();
    assert.equal(await composer.inputValue(), blockedDraft);
    assert.equal(projectRequests.length, start);
    await composer.fill("");
    unavailable.runtimeStatus = previousStatus;
    await page.reload();
    await bubbles.filter({ hasText: "已核对" }).waitFor();
    assert.equal(projectRequests.length, start);
    const sendProject = async (text, expected) => {
      await composer.fill(text);
      await composer.press("Enter");
      await bubbles.filter({ hasText: expected }).waitFor();
      await page.waitForFunction(() => document.querySelector(".wp-composer textarea, .composer textarea")?.value === "");
    };
    await sendProject("@Codex @Claude Code @Codex 请检查", "请检查");
    assert.deepEqual(projectRequests[start].mentionMemberIds, ["Codex", "Claude Code"]);
    assert.equal(projectRequests[start].content, "@Codex @Claude Code @Codex 请检查");
    const reply = button("引用回复");
    await reply.click();
    if (!legacy) {
      for (const action of [reply, button("取消引用")]) {
        const bounds = await action.boundingBox();
        assert.ok(bounds && bounds.height >= 44 && bounds.width >= 44 && bounds.x >= 0 && bounds.x + bounds.width <= 390,
          `Reply controls must fit a phone and provide 44px touch targets, got ${JSON.stringify(bounds)}`);
      }
    }
    await button("取消引用").click();
    await sendProject("单独提问", "单独提问");
    assert.deepEqual(projectRequests[start + 1].mentionMemberIds, []);
    assert.equal(projectRequests[start + 1].content, "单独提问");
    await reply.click();
    await button("取消引用").waitFor();
    await sendProject("@Claude Code 继续", "引用 Codex 的消息");
    assert.deepEqual(projectRequests[start + 2].mentionMemberIds, ["Claude Code"]);
    assert.equal(projectRequests[start + 2].content, `[引用消息 ${sourceId}]\n@Claude Code 继续`);
    assert.ok(!(await page.locator("body").innerText()).includes(sourceId));
    await button("取消引用").waitFor({ state: "hidden" });
    await sendProject("@Claude Code 新任务", "新任务");
    assert.equal(projectRequests[start + 3].content, "@Claude Code 新任务");
    assert.equal(projectRequests.length, start + 4);

    // A click changes the intended destination immediately, before B has loaded.
    await page.setViewportSize({ width: 1800, height: 980 });
    destination.messages = [{
      id: "destination-source", groupId: destination.group.id, senderMemberId: "Codex",
      content: "目标群已加载", createdAt: 1, status: "completed",
    }];
    const groupButton = (name) => page.locator(legacy ? ".group-item" : "button.group").filter({ hasText: name });
    const inDestination = bubbles.filter({ hasText: "目标群已加载" });
    const sendButton = page.locator(legacy ? ".send-btn" : ".composer .send");
    await holdNextGroupState(destination.group.id);
    await groupButton(destination.group.name).click();
    await waitForHeldResponse();
    assert.ok(await composer.isHidden() || await composer.isDisabled(),
      "Group switch: the previous group's editor still accepts input while B is loading");
    assert.ok(await sendButton.isHidden() || await sendButton.isDisabled(),
      "Group switch: sending to the previous group is still enabled while B is loading");
    assert.equal(projectRequests.length, start + 4);
    await releaseResponse();
    await inDestination.waitFor();
    await sendProject("只发给目标群", "只发给目标群");
    assert.equal(projectRequests[start + 4].groupId, destination.group.id);

    // A refresh after a legitimate send in A can finish after the user has already opened B.
    await groupButton(reopenedProject.group.name).click();
    await bubbles.filter({ hasText: "已核对" }).waitFor();
    await holdNextGroupState(reopenedProject.group.id);
    await composer.fill("源群刷新中");
    await composer.press("Enter");
    await waitForHeldResponse();
    assert.equal(projectRequests[start + 5].groupId, reopenedProject.group.id);
    await groupButton(destination.group.name).click();
    await inDestination.waitFor();
    await releaseResponse();
    assert.ok(await inDestination.isVisible(), "Group switch: late response from A replaced B");
    await sendProject("目标群后续消息", "目标群后续消息");
    assert.equal(projectRequests[start + 6].groupId, destination.group.id);
    assert.equal(projectRequests.length, start + 7);

    // BR-054–060: a handoff is a server projection bound to a message and its sender.
    const fields = {
      objective: "梳理需求", completed: "检查了入口", paths: "src/chat/" + "long-path-".repeat(9) + "index.ts",
      decisions: "保持原协议", verification: "单测通过", openIssues: "无", nextSteps: "验证重启",
    };
    const statuses = ["delivered", "declined", "invalid", "missing"];
    const previousRuns = reopenedProject.runs;
    logsOwner.authUserId = "seed-user-root";
    const sceneGroup = reopenedProject.group.id;
    reopenedProject.runs = [
      { id: "scene-from", groupId: sceneGroup, agentMemberId: "Codex", depth: 0,
        outputMessageId: "source-delivered", createdAt: 1, status: "completed" },
      { id: "scene-to", groupId: sceneGroup, agentMemberId: "Claude Code", depth: 1, createdAt: 2,
        rootMessageId: "source-delivered", parentRunId: "scene-from", status: "completed" },
    ];
    reopenedProject.delegations = [{ runId: "scene-to", fromMemberId: "Codex", kind: "task" }];
    reopenedProject.collaborations = [{
      id: "scene-request", messageId: "source-declined", direction: "outgoing", question: "核对进度",
      scope: "tasks", status: "pending", peerName: "设计组", summary: "ci-withheld-answer",
    }];
    reopenedProject.messages = statuses.map((status, index) => ({
      id: "source-" + status, groupId: reopenedProject.group.id, senderMemberId: "Codex",
      content: "交接场景 " + (index + 1), createdAt: index + 1, status: "completed",
    }));
    reopenedProject.messages.push({
      id: "copied", groupId: reopenedProject.group.id, senderMemberId: "owner",
      content: "!handoff " + JSON.stringify({ target: "Claude Code", ...fields }), createdAt: 5, status: "completed",
    });
    reopenedProject.handoffs = statuses.map(status => ({
      sourceMessageId: "source-" + status, sourceMemberId: "Codex", targetMemberId: "Claude Code",
      status, fields: status === "delivered" ? fields : null,
    }));
    reopenedProject.handoffs.push(
      { ...reopenedProject.handoffs[0], sourceMessageId: "copied" },
      { ...reopenedProject.handoffs[0], sourceMessageId: "not-loaded" },
    );
    if (!legacy) await page.setViewportSize({ width: 390, height: 740 });
    await page.reload();
    await bubbles.filter({ hasText: "!handoff" }).waitFor();
    const cards = page.getByRole("group", { name: "交接卡片", exact: true });
    await cards.first().waitFor();
    assert.equal(await cards.count(), 4, "Render only handoffs bound to the source message and sender");
    const delivered = cards.filter({ hasText: "已交接" });
    assert.match(await delivered.innerText(), /Codex\s*→\s*Claude Code/);
    assert.deepEqual(await delivered.locator("dt").allTextContents(),
      ["目标", "完成工作", "修改路径", "技术决策", "验证结果", "遗留问题", "下一步注意事项"]);
    assert.deepEqual(await delivered.locator("dd").allTextContents(), Object.values(fields));
    const summary = delivered.locator("summary");
    assert.ok(await summary.evaluate(el => el.offsetHeight >= 44 && el.offsetWidth >= 44));
    assert.ok(await delivered.evaluate(el => el.scrollWidth <= el.clientWidth));
    await summary.click();
    await delivered.locator("dl").waitFor({ state: "hidden" });
    await summary.click();
    await delivered.locator("dl").waitFor();
    const skipped = cards.filter({ hasText: "未交接" });
    assert.equal(await skipped.count(), 3);
    for (const reason of ["发送方判断无需交接", "交接字段不合格", "缺少交接信息"]) {
      const warning = skipped.filter({ hasText: reason });
      assert.match(await warning.innerText(), /可继续执行/);
      assert.equal(await warning.locator("dd").count(), 0);
    }
    await page.locator(legacy ? ".group-nav" : "#tabs").getByRole("button", { name: /场景/ }).click();
    const scene = page.getByRole("region", { name: "任务与协作" });
    await scene.getByText("协作关系 · 委派 1 · A2A 交接 4 · 跨群 1", { exact: true }).click();
    const edge = scene.getByRole("list", { name: "任务委派关系" });
    assert.match(await edge.innerText(), /Codex\s*→\s*Claude Code/);
    assert.equal(await scene.getByRole("group", { name: "交接卡片" }).count(), 4);
    await scene.getByText("等待授权", { exact: true }).waitFor();
    assert.doesNotMatch(await scene.innerText(), /ci-withheld-answer/);
    assert.ok(await scene.evaluate(el => el.scrollWidth <= el.clientWidth + 1));
    await page.getByRole("group", { name: "成员执行状态" }).getByRole("button", { name: /Codex/ }).first().click();
    const desk = page.getByRole("dialog", { name: "场景任务" });
    assert.ok(await desk.isVisible(), "BR-320 clicking a named actor must open its task desk");
    const beforeDispatch = projectRequests.length;
    const actorLog = desk.getByRole("region", { name: "历史任务与用量" });
    assert.equal(await actorLog.getByRole("listitem").count(), 0);
    await button("查看历史与用量").click();
    await actorLog.getByText("已上报 Token 19 · 1 次用量未知").waitFor();
    await actorLog.getByText("耗时 未提供 · Token 未提供").waitFor();
    await button("更早记录").click();
    await actorLog.getByText("耗时 12 ms · Token 19").waitFor();
    await button("较新记录").click();
    await actorLog.getByText("运行编号 latest").waitFor();
    await button("收起历史").click();
    await desk.getByLabel("任务内容").fill("只核对入口");
    const targets = desk.getByRole("region", { name: "选择接收成员" });
    const receiver = targets.getByRole("button", { name: "Claude Code", exact: true });
    await targets.getByText("⠿ 拖动草稿").dragTo(receiver);
    assert.equal(await receiver.getAttribute("aria-pressed"), "true");
    assert.equal(projectRequests.length, beforeDispatch);
    assert.ok(await desk.evaluate(el => el.scrollWidth <= el.clientWidth + 1));
    await button("发送给 Claude Code").click();
    await desk.waitFor({ state: "hidden" });
    assert.equal(projectRequests.length, beforeDispatch + 1);
    assert.deepEqual(projectRequests.at(-1), {
      groupId: sceneGroup, senderMemberId: "owner", content: "只核对入口", mentionMemberIds: ["Claude Code"],
    });
    const beforeDecoration = calls.length;
    const decorate = button("布置场景");
    await decorate.click();
    const editor = page.getByRole("dialog", { name: "布置场景" });
    await editor.getByLabel("房间主题").selectOption("garden");
    await editor.getByLabel("场景布局").selectOption("circle");
    await editor.getByLabel("角色配色").first().selectOption("amber");
    await editor.getByLabel("头饰").first().selectOption("ears");
    await editor.getByRole("button", { name: "后移", exact: true }).first().click();
    assert.ok(await editor.evaluate(el => el.scrollWidth <= el.clientWidth + 1));
    await editor.locator('[data-layout="circle"][data-theme-name="garden"] canvas').waitFor();
    await button("保存场景").click();
    await editor.waitFor({ state: "hidden" });
    await page.locator('[data-layout="circle"][data-theme-name="garden"] canvas').waitFor();
    assert.deepEqual(reopenedProject.scene.actors[1], {
      memberId: reopenedProject.members.find(m => m.kind === "agent").id, tone: "amber", accessory: "ears",
    });
    await decorate.click();
    await button("恢复默认").click();
    await editor.locator('[data-layout="zones"] canvas').waitFor();
    await editor.getByRole("button", { name: "取消", exact: true }).click();
    assert.equal(calls.slice(beforeDecoration).filter(c => c === "update_group_scene_cmd").length, 1);
    await button(legacy ? "返回聊天" : "返回协作 ↗").click();
    delete reopenedProject.scene;
    logsOwner.authUserId = ownerAccount;
    reopenedProject.runs = previousRuns;
    delete reopenedProject.delegations;
    delete reopenedProject.collaborations;
    await sendProject("继续处理", "继续处理");
    assert.equal(projectRequests.length, start + 9);
    delete reopenedProject.handoffs;

    // BR-061–078: pending decisions must not block sending or management of waiting requests.
    reopenedProject.queue = {
      pending: ["直接处理", "需要补充", "换人处理", "可以略过", "停止本次"].map((title, i) =>
        queueItem("p" + (i + 1), title, "执行失败")),
      waiting: [queueItem("w1", "等待甲"), queueItem("w2", "等待乙"), queueItem("w3", `[引用消息 ${sourceId}]\n等待丙`)],
    };
    const queueStart = queueActions.length;
    await page.reload();
    await bubbles.filter({ hasText: "交接场景 1" }).waitFor();
    const manage = button("管理队列");
    assert.ok(await manage.isVisible(), "BR-061: a paused queue must be visible in chat");
    await page.getByText("队列已暂停", { exact: true }).first().waitFor();
    await sendProject("暂停期间追加需求", "暂停期间追加需求");
    await manage.click();
    const queue = page.getByRole("dialog", { name: "任务队列" });
    const row = text => queue.getByRole("article").filter({ hasText: text });
    const act = (text, name) => row(text).getByRole("button", { name, exact: true }).click();
    await row("暂停期间追加需求").waitFor();
    if (!legacy) {
      assert.ok(await queue.evaluate(el => el.scrollWidth <= el.clientWidth));
      assert.ok(await row("等待甲").getByRole("button", { name: "插队" }).evaluate(el => el.offsetHeight >= 44 && el.offsetWidth >= 44));
    }
    await act("直接处理", "直接重试");
    await row("直接处理").waitFor({ state: "hidden" });
    await act("需要补充", "补充指令后重试");
    await queue.getByLabel("补充指令", { exact: true }).fill("保留日志");
    await act("需要补充", "确认重试");
    await row("需要补充").waitFor({ state: "hidden" });
    await act("换人处理", "更换 Agent");
    await queue.getByLabel("改用 Agent").selectOption("Claude Code");
    await act("换人处理", "确认重试");
    await row("换人处理").waitFor({ state: "hidden" });
    await act("可以略过", "跳过");
    await row("可以略过").waitFor({ state: "hidden" });
    assert.ok(!(await queue.innerText()).includes(sourceId), "Queue must not display raw reply IDs");
    await act("等待丙", "修改指令");
    assert.equal(await queue.getByLabel("等待指令").inputValue(), "等待丙");
    await queue.getByLabel("等待指令").fill("修改后的任务");
    await act("等待丙", "保存指令");
    await row("修改后的任务").waitFor();
    const waiting = queue.getByRole("region", { name: "等待执行" }).getByRole("article");
    await act("等待乙", "上移");
    await waiting.first().filter({ hasText: "等待乙" }).waitFor();
    if (legacy) await row("等待乙").getByText("拖动排序").dragTo(row("等待甲"));
    else await act("等待乙", "下移");
    await waiting.first().filter({ hasText: "等待甲" }).waitFor();
    await act("等待甲", "取消任务");
    await row("等待甲").waitFor({ state: "hidden" });
    await act("等待乙", "插队");
    await row("插队任务失败").waitFor();
    await act("停止本次", "终止本次需求");
    await act("停止本次", "确认终止");
    await row("停止本次").waitFor({ state: "hidden" });
    await row("插队任务失败").waitFor();
    await row("暂停期间追加需求").waitFor();
    await button("清空等待队列").click();
    await button("确认清空").click();
    await row("暂停期间追加需求").waitFor({ state: "hidden" });
    await act("插队任务失败", "跳过");
    await queue.waitFor({ state: "hidden" });
    assert.deepEqual(queueActions.slice(queueStart), [
      { action: "retry", runId: "p1" },
      { action: "retry", runId: "p2", instruction: "保留日志" },
      { action: "retry", runId: "p3", agentMemberId: "Claude Code" },
      { action: "skip", runId: "p4" },
      { action: "edit", runId: "w3", instruction: `[引用消息 ${sourceId}]\n修改后的任务` },
      { action: "reorder", order: ["w2", "w1", "w3", "w4"] },
      { action: "reorder", order: ["w1", "w2", "w3", "w4"] },
      { action: "cancel", runId: "w1" },
      { action: "jump", runId: "w2" },
      { action: "terminate", runId: "p5" },
      { action: "clear" },
      { action: "skip", runId: "w2" },
    ].map(action => ({ groupId: reopenedProject.group.id, ...action })));
    // BR-079–088. The server owns the five-minute threshold. Advance its projection via refresh.
    const groupId = reopenedProject.group.id;
    const controlStart = queueActions.length;
    const stopStart = stoppedRuns.length;
    reopenedProject.messages = [{
      id: "request", groupId, senderMemberId: "owner", content: "检查源文件", createdAt: 1, status: "completed",
    }];
    reopenedProject.queue = { pending: [], waiting: [] };
    projectRun("active");
    await page.reload();
    await bubbles.filter({ hasText: "检查源文件" }).waitFor();
    const sceneStatus = async label => {
      await page.locator(legacy ? ".group-nav" : "#tabs").getByRole("button", { name: /场景/ }).click();
      const actors = page.getByRole("group", { name: "成员执行状态" });
      await actors.getByRole("button", { name: new RegExp("Codex.*" + label) }).waitFor();
      assert.equal(await actors.getByText("alice", { exact: true }).count(), 0);
      const progress = page.getByRole("region", { name: "任务与协作" });
      if (label === "工作") {
        await progress.getByText("检查源文件", { exact: true }).waitFor();
        await progress.getByText("Codex · 流式输出", { exact: true }).waitFor();
      } else {
        await progress.getByText("暂无执行中的任务", { exact: true }).waitFor();
      }
      await actors.getByRole("button", { name: /Codex/ }).first().click();
      if (label === "工作") {
        await desk.getByText("当前进度 active", { exact: true }).waitFor();
        await desk.getByRole("button", { name: "暂停任务" }).click();
        await desk.getByText(/不支持原地挂起/).waitFor();
        await desk.getByRole("button", { name: "立即停止" }).waitFor();
      } else {
        await desk.getByRole("button", { name: "恢复执行" }).waitFor();
      }
      await desk.getByRole("button", { name: "关闭弹窗" }).click();
      assert.ok(await actors.getByRole("button").first().evaluate(el => el.offsetHeight >= 44 && el.offsetWidth >= 44));
      await button(legacy ? "返回聊天" : "返回协作 ↗").click();
    };
    await sceneStatus("工作");
    const bar = page.getByRole("region", { name: "群任务队列" });
    assert.ok(await bar.isVisible(), "BR-082: a running task must expose progress without waiting items");
    await bar.getByText(/流式输出/).waitFor();
    assert.ok(await bubbles.filter({ hasText: "当前进度 active" }).isVisible(), "Show the running task in chat");
    await page.evaluate(groupId => window.emitChat({
      groupId, kind: "message_delta", runId: "active", messageId: "output-active", channel: "final",
      delta: '，已校验\n!delivery {"files":["not-for-chat"]}\n!version {"name":"next","reason":"hidden"}\n!ask {"question":"hidden"}\n!roadmap {"what":"hidden"}\n!wave-plan {"title":"hidden"}\n!wave-check {"decision":"hidden"}\n!precheck {"decision":"hidden"}\n!git {"action":"diff"}',
    }), groupId);
    await bubbles.filter({ hasText: "当前进度 active，已校验" }).waitFor();
    assert.doesNotMatch(await page.locator("body").innerText(), /!(delivery|version|ask|roadmap|wave-plan|wave-check|precheck|git)/);
    reopenedProject.messages.at(-1).content += "，已校验";
    assert.equal(await bar.getByRole("alert").count(), 0);
    const warn = async id => {
      reopenedProject.queue.running.warningId = id;
      await page.evaluate(groupId => window.emitChat({ groupId, kind: "refresh" }), groupId);
    };
    await warn("warning-1");
    await bar.getByRole("alert").filter({ hasText: "5 分钟" }).waitFor();
    assert.equal(stoppedRuns.length, stopStart, "Silence must not stop a task");
    const groupTabs = page.locator(legacy ? ".group-nav" : "#tabs");
    await groupTabs.getByRole("button", { name: /交付/ }).click();
    assert.ok(await bar.getByRole("alert").isVisible(), "Keep the active group's silence warning across tabs");
    await groupTabs.getByRole("button", { name: /协作/ }).click();
    if (!legacy) {
      assert.ok(await bar.evaluate(el => el.scrollWidth <= el.clientWidth));
      assert.ok(await button("立即停止").evaluate(el => el.offsetHeight >= 44 && el.offsetWidth >= 44));
    }
    await button("继续等待").click();
    await bar.getByRole("alert").waitFor({ state: "hidden" });
    await manage.click();
    const active = queue.getByRole("region", { name: "正在执行" });
    await active.getByText("当前进度 active，已校验", { exact: true }).waitFor();
    await active.locator("summary").filter({ hasText: "工具日志" }).click();
    await active.getByText("工具日志：已读取项目目录", { exact: true }).waitFor();
    await active.getByRole("button", { name: /展开轨迹/ }).click();
    await active.getByText("开始流式输出", { exact: true }).waitFor();
    await button("追加指令").click();
    await active.getByText(/本轮结束后.*原 Agent.*优先/).waitFor();
    const extra = active.getByLabel("追加内容");
    await extra.fill("测".repeat(2001));
    assert.ok(await button("提交追加指令").isDisabled());
    await extra.fill("请同时核对日志");
    await button("提交追加指令").click();
    await active.getByText("请同时核对日志", { exact: true }).waitFor();
    await button("暂停任务").click();
    const notice = await active.innerText();
    for (const text of ["不支持原地挂起", "中断", "新建关联运行", "原指令", "已产生的输出", "保留", "不会回滚"]) {
      assert.ok(notice.includes(text), `Pause dialog must explain ${text}`);
    }
    await active.getByRole("button", { name: "返回" }).click();
    assert.equal(queueActions.length, controlStart + 2);
    await button("暂停任务").click();
    await button("确认中断").click();
    await button("恢复执行").waitFor();
    if (!legacy) await bubbles.filter({ hasText: "当前进度 active" }).getByText("已中断").waitFor();
    await queue.getByText("请同时核对日志", { exact: true }).waitFor();
    await page.reload();
    await sceneStatus("暂停");
    await manage.click();
    assert.equal(queueActions.length, controlStart + 3, "Reload must not automatically resume");
    await button("恢复执行").click();
    await active.getByText("当前进度 resumed", { exact: true }).waitFor();
    await warn("warning-2");
    await active.getByRole("alert").filter({ hasText: "5 分钟" }).waitFor();
    assert.equal(stoppedRuns.length, stopStart);
    await active.getByRole("button", { name: "立即停止", exact: true }).click();
    await queue.getByRole("region", { name: "待处理" }).waitFor();
    assert.deepEqual(stoppedRuns.slice(stopStart), ["resumed"]);
    assert.deepEqual(queueActions.slice(controlStart), [
      { action: "continue_waiting", groupId, runId: "active", warningId: "warning-1" },
      { action: "append", groupId, runId: "active", instruction: "请同时核对日志" },
      { action: "pause", groupId, runId: "active" },
      { action: "resume", groupId, runId: "active" },
    ]);
    await page.keyboard.press("Escape");
    await queue.waitFor({ state: "hidden" });
    await page.reload();
    const historical = page.locator(legacy ? ".wp-row" : "article.message");
    const original = historical.filter({ hasText: "当前进度 active" });
    await original.waitFor();
    assert.ok(await original.getByText("请同时核对日志", { exact: true }).isVisible(),
      "Show appended instructions on the original run after reload");
    assert.equal(await historical.filter({ hasText: "当前进度 resumed" }).getByText("请同时核对日志").count(), 0);
    await exerciseSceneControls({ page, legacy, desk, groupId, reopenedProject, projectRun, queueActions, stoppedRuns });
    // BR-092: delivery data is requested for one run, never derived from the shared workspace.
    delete reopenedProject.queue;
    const beforeDelivery = deliveryCalls.length;
    const sessionWorker = reopenedProject.members.find(member => member.id === "Codex");
    const previousAdapter = sessionWorker.adapter;
    sessionWorker.adapter = "codex";
    reopenedProject.runs = ["delivery-a", "delivery-b"].map(id => ({
      cliSession: id === "delivery-a" ? "new" : "resumed", cliSessionId: "opaque-session-secret",
      id, groupId, agentMemberId: "Codex", rootMessageId: "request", outputMessageId: "out-" + id,
      status: "completed", createdAt: 2, startedAt: 2, completedAt: 1236, depth: 0,
    }));
    // BR-201, BR-204: only server-projected categories and counts, in request order.
    reopenedProject.runs[0].contextReads = [
      { kind: "history", count: 0, query: "private-lookup" }, { kind: "knowledge", count: 2 }, { kind: "history", count: 10 },
    ];
    reopenedProject.messages = reopenedProject.runs.map((run, i) => ({
      id: run.outputMessageId, groupId, senderMemberId: run.agentMemberId, parentRunId: run.id,
      status: "completed", content: i === 0 ? "完成第一项" : "完成第二项", createdAt: i + 3,
      hasThinking: !i, hasArtifact: !i,
    }));
    reopenedProject.messages[0].content = JSON.stringify({ v: 1, parts: [
      { channel: "artifact", text: "private-lookup" },
      { channel: "final", text: '!context-read {"kind":"history","query":"private-lookup"}' },
      { channel: "final", text: "完成第一项" },
    ] });
    await page.reload();
    const first = historical.filter({ hasText: "完成第一项" });
    const second = historical.filter({ hasText: "完成第二项" });
    await first.waitFor();
    if (legacy) await page.setViewportSize({ width: 390, height: 740 });
    const reads = scope => scope.getByRole("note", { name: "主动检索", exact: true });
    const verifyReads = async scope => {
      const summary = reads(scope);
      assert.equal(await summary.count(), 1, "BR-204: missing the projected lookup summary");
      assert.deepEqual(await summary.locator("span").allTextContents(), ["用户原文 · 0 条", "项目知识 · 2 条", "用户原文 · 10 条"]);
      assert.ok(await summary.evaluate(el => el.scrollWidth <= el.clientWidth));
      assert.doesNotMatch(await scope.innerText(), /private-lookup|!context-read|思考过程|分析与执行过程|工具日志|中间产物/);
    };
    await verifyReads(first);
    assert.equal(await reads(second).count(), 0);
    // BR-197: trust only the projected state. Raw session handles are not a UI fallback.
    const sessionLabel = scope => scope.getByRole("note", { name: "CLI 会话状态" });
    assert.equal(await sessionLabel(first).count(), 1, "BR-197: show CLI session status for each run");
    assert.match(await sessionLabel(first).innerText(), /已新建/);
    assert.match(await sessionLabel(second).innerText(), /已复用/);
    assert.doesNotMatch(await page.locator("body").innerText(), /opaque-session-secret/);
    for (const [status, label] of [["unavailable", "无法复用"], ["rebuilt", "失效后已重建"], ["isolated", "独立执行"]]) {
      reopenedProject.runs[0].cliSession = status;
      await page.evaluate(id => window.emitChat({ groupId: id, kind: "refresh" }), groupId);
      await sessionLabel(first).filter({ hasText: label }).waitFor();
      assert.ok(await sessionLabel(first).evaluate(el => el.scrollWidth <= el.clientWidth));
    }
    reopenedProject.runs[0].cliSession = "opaque-session-secret";
    await page.evaluate(id => window.emitChat({ groupId: id, kind: "refresh" }), groupId);
    await sessionLabel(first).waitFor({ state: "detached" });
    assert.doesNotMatch(await page.locator("body").innerText(), /opaque-session-secret/);
    reopenedProject.runs[0].cliSession = "new";
    const showDelivery = scope => scope.getByRole("button", { name: "交付结果", exact: true });
    if (legacy) await page.setViewportSize({ width: 1800, height: 980 });
    assert.ok(await showDelivery(first).isVisible(), "BR-092: completed output has no delivery evidence entry");
    assert.equal(deliveryCalls.length, beforeDelivery);
    await showDelivery(first).click();
    const delivery = page.getByRole("region", { name: "交付结果", exact: true });
    await delivery.getByText("运行耗时", { exact: true }).waitFor();
    await delivery.getByText("1234 毫秒", { exact: true }).waitFor();
    assert.deepEqual(await delivery.locator("thead th").allTextContents(), ["交付项", "适配器数据", "Agent 自报"]);
    assert.deepEqual(await delivery.locator("tbody th").allTextContents(), ["文件", "Diff", "Token", "测试", "交付物"]);
    for (const [column, evidence] of [[2, adapterEvidence], [3, reportedEvidence]]) {
      assert.deepEqual(await delivery.locator(`tbody td:nth-child(${column})`).allTextContents(),
        [evidence.files[0], evidence.diff, String(evidence.tokens ?? "未提供"), evidence.tests[0], evidence.artifacts[0]]);
    }
    assert.equal(await delivery.locator("em, a").count(), 0, "Evidence must render as plain text");
    assert.ok(await delivery.evaluate(el => el.scrollWidth <= el.clientWidth));
    if (!legacy) assert.ok(await button("收起交付结果").evaluate(el => el.offsetHeight >= 44));
    await button("收起交付结果").click();
    await page.setViewportSize({ width: 1800, height: 980 });
    await page.reload();
    const memberRow = page.locator(legacy ? ".wp-m-row" : ".memberRow").filter({ hasText: "Codex" });
    await memberRow.click();
    const memberInfo = page.locator(legacy ? ".member-detail" : ".pv-root dialog");
    await memberInfo.waitFor();
    assert.match(await memberInfo.innerText(), /模型或角色.*保留会话/);
    assert.match(await memberInfo.innerText(), /工作区或 CLI.*所有版本.*失效/);
    // BR-279: the desktop editor reads private settings only on request.
    const previousRole = sessionWorker.roleDescription;
    const edits = calls.filter(c => c === "update_worker_profile").length;
    await memberInfo.getByRole("button", { name: "编辑成员资料" }).click();
    const workerForm = memberInfo.getByRole("form", { name: "执行成员资料" });
    await workerForm.getByLabel("角色说明").fill("验收编辑");
    await workerForm.getByLabel("专属系统提示").fill("只在本成员使用");
    await workerForm.getByRole("button", { name: "保存成员资料" }).click();
    await memberInfo.getByText("成员资料已保存。", { exact: true }).waitFor();
    assert.equal(calls.filter(c => c === "update_worker_profile").length, edits + 1);
    assert.equal(sessionWorker.roleDescription, "验收编辑");
    assert.equal(workerPrompts.get(sessionWorker), "只在本成员使用");
    assert.ok(!JSON.stringify(reopenedProject).includes("只在本成员使用"));
    workerPrompts.delete(sessionWorker);
    sessionWorker.roleDescription = previousRole;
    // BR-293: a custom model outside the catalog survives closing the editor.
    const configureModel = memberInfo.getByRole("button", { name: "配置模型", exact: true });
    const modelEditor = memberInfo.getByRole("form", { name: "成员模型" });
    const modelName = modelEditor.getByLabel("模型名称", { exact: true });
    for (const model of ["fixture/desktop-model:1", ""]) {
      await configureModel.click();
      assert.equal(await modelName.inputValue(), sessionWorker.model ?? "");
      await modelName.fill(model);
      const options = modelEditor.locator("datalist option");
      assert.ok(!(await options.evaluateAll(rows => rows.map(r => r.value))).includes("fixture/from-cli"));
      await modelEditor.getByRole("button", { name: "刷新候选", exact: true }).click();
      await modelEditor.getByText(/实时候选/).first().waitFor();
      assert.deepEqual(await options.evaluateAll(rows => rows.map(r => r.value)), ["fixture/from-cli"]);
      assert.equal(await modelName.inputValue(), model);
      await modelEditor.getByRole("button", { name: "保存模型" }).click();
      await modelEditor.waitFor({ state: "hidden" });
      await memberInfo.getByText("模型已保存。", { exact: true }).waitFor();
      assert.equal(sessionWorker.model, model || null);
    }
    // BR-281: narrow this member's panel access independently of CLI choice.
    const configureTools = memberInfo.getByRole("button", { name: "配置面板工具", exact: true });
    await configureTools.click();
    const toolForm = memberInfo.getByRole("form", { name: "面板工具权限" });
    await toolForm.getByRole("checkbox", { name: "跨群协作" }).uncheck();
    await toolForm.getByRole("button", { name: "保存面板工具权限" }).click();
    await memberInfo.getByText("面板工具权限已保存。", { exact: true }).waitFor();
    assert.deepEqual(panelTools.get(sessionWorker), { contextLookup: true, gitActions: true, crossGroup: false });
    const configureLimits = memberInfo.getByRole("button", { name: "配置 CLI 限制", exact: true });
    const limitsForm = memberInfo.getByRole("form", { name: "CLI 限制" });
    const limitSwitch = limitsForm.getByRole("checkbox", { name: "启用原生限制" });
    await configureLimits.click();
    assert.equal(await limitSwitch.isChecked(), false);
    await limitSwitch.check();
    await limitsForm.getByRole("button", { name: "保存 CLI 限制" }).click();
    await memberInfo.getByText("CLI 限制已保存。", { exact: true }).waitFor();
    assert.equal(cliLimits.get(sessionWorker), true);
    // BR-280: the choice belongs to this member and is loaded only on demand.
    const chooseEffort = memberInfo.getByRole("button", { name: "配置推理强度", exact: true });
    const level = memberInfo.getByRole("combobox", { name: "推理强度", exact: true });
    await chooseEffort.click();
    assert.equal(await level.inputValue(), "");
    await level.selectOption("low");
    await memberInfo.getByRole("button", { name: "保存推理强度", exact: true }).click();
    await memberInfo.getByText("推理强度已保存。", { exact: true }).waitFor();
    assert.equal(efforts.get(sessionWorker), "low");
    // BR-283: the old session is retired only after the user confirms the switch.
    const targetCli = memberInfo.getByRole("combobox", { name: "目标 CLI" });
    await targetCli.selectOption("claude-code");
    const switchButton = memberInfo.getByRole("button", { name: "切换 CLI", exact: true });
    const previousChanges = calls.filter(c => c === "switch_member_cli").length;
    page.once("dialog", dialog => dialog.dismiss());
    await switchButton.click();
    assert.equal(sessionWorker.adapter, "codex");
    assert.equal(calls.filter(c => c === "switch_member_cli").length, previousChanges);
    page.once("dialog", dialog => dialog.accept());
    await switchButton.click();
    await page.waitForFunction(() => {
      const select = document.querySelector(".cli-switch select");
      return select?.value === "claude-code" && !select.disabled &&
        select.closest("section").textContent.includes("原生登录");
    });
    assert.equal(calls.filter(c => c === "switch_member_cli").length, previousChanges + 1);
    assert.equal(sessionWorker.adapter, "claude-code");
    assert.ok(!efforts.has(sessionWorker));
    await configureTools.click();
    assert.equal(await toolForm.getByRole("checkbox", { name: "跨群协作" }).isChecked(), false);
    await toolForm.getByRole("button", { name: "取消", exact: true }).click();
    await configureLimits.click();
    assert.equal(await limitSwitch.isChecked(), true);
    await limitsForm.getByRole("button", { name: "取消", exact: true }).click();
    cliLimits.delete(sessionWorker);
    panelTools.delete(sessionWorker);
    sessionWorker.adapter = "mock";
    await page.evaluate(id => window.emitChat({ groupId: id, kind: "refresh" }), groupId);
    await memberInfo.getByText(/模型或角色.*保留会话/).waitFor({ state: "hidden" });
    assert.ok(await memberInfo.isVisible());
    await memberInfo.getByRole("button", { name: "关闭", exact: true }).click();
    sessionWorker.adapter = previousAdapter;
    const details = page.locator(legacy ? ".run-details" : ".rightCard").filter({ hasText: legacy ? "运行详情" : "关联运行" });
    const selectRun = message => legacy
      ? message.getByRole("button", { name: "详情", exact: true }).click()
      : message.locator(".bubble").click();
    await selectRun(first);
    await sessionLabel(details).filter({ hasText: "已新建" }).waitFor();
    await verifyReads(details);
    await holdResponse("get_run_delivery", "delivery-a");
    await showDelivery(details).click();
    await waitForHeldResponse();
    await selectRun(second);
    await sessionLabel(details).filter({ hasText: "已复用" }).waitFor();
    assert.equal(await reads(details).count(), 0);
    assert.doesNotMatch(await details.innerText(), /opaque-session-secret/);
    await showDelivery(details).click();
    await delivery.getByText("未提供", { exact: true }).first().waitFor();
    await releaseResponse();
    assert.equal(await delivery.getByText("未提供", { exact: true }).count(), 11);
    assert.ok(!(await page.locator("body").innerText()).includes("src/adapter.ts"));
    await holdResponse("get_run_delivery", "delivery-a");
    await showDelivery(first).click();
    await waitForHeldResponse();
    await groupButton(destination.group.name).click();
    await inDestination.waitFor();
    await releaseResponse();
    assert.equal(await delivery.count(), 0);
    assert.deepEqual(deliveryCalls.slice(beforeDelivery), ["delivery-a", "delivery-a", "delivery-b", "delivery-a"]);
    // B12-B14: one project-only rule set at both entry points, scoped to the creator.
    groupRules = { groupId, canEdit: true, announcement: "", reviewRules: [], conflictKeywords: [] };
    const beforeRules = ruleSaves.length;
    if (!legacy) await page.setViewportSize({ width: 390, height: 740 });
    await page.reload();
    await first.waitFor();
    const openRules = async (announcement = false) => {
      if (legacy) await page.getByRole("tab", { name: "设置", exact: true }).click();
      else await page.getByTitle(announcement ? "群公告" : "群设置", { exact: true }).click();
    };
    const rulesView = page.getByRole("region", { name: "群规则", exact: true });
    const field = name => rulesView.getByLabel(name, { exact: true });
    const rulesButton = name => rulesView.getByRole("button", { name, exact: true });
    if (!legacy) assert.ok(await button("群设置").evaluate(el => el.offsetWidth >= 44 && el.offsetHeight >= 44));
    await openRules();
    await rulesView.waitFor();
    await checkBoundaries(page);
    if (legacy) {
      await page.getByText(/更换群工作区后.*本群所有版本.*失效/).waitFor();
      await page.getByText(/更换成员工作区后.*该成员所有版本.*失效/).waitFor();
    }
    await field("群公告").fill("交付时列出测试依据");
    await field("冲突关键词").fill("  删除数据  \n\n直接发布");
    await rulesButton("添加审查规则").click();
    assert.ok(await rulesButton("保存群规则").isDisabled());
    await field("审查人").selectOption("Claude Code");
    await rulesButton("添加审查规则").click();
    const secondRule = rulesView.getByRole("group", { name: "审查规则 2" });
    await secondRule.getByLabel("触发条件").selectOption("agent");
    await secondRule.getByLabel("执行者").selectOption("Codex");
    await secondRule.getByLabel("审查人").selectOption("Claude Code");
    await secondRule.getByRole("button", { name: "上移" }).click();
    await rulesButton("添加审查规则").click();
    const thirdRule = rulesView.getByRole("group", { name: "审查规则 3" });
    await thirdRule.getByLabel("触发条件").selectOption("keyword");
    await thirdRule.getByLabel("指令关键词").fill("  数据库  ");
    await thirdRule.getByLabel("审查人").selectOption("Codex");
    await thirdRule.getByRole("button", { name: "上移" }).click();
    assert.ok(await rulesView.evaluate(el => el.scrollWidth <= el.clientWidth));
    if (!legacy) assert.ok(await rulesButton("保存群规则").evaluate(el => el.offsetHeight >= 44));
    await rulesButton("保存群规则").click();
    await rulesView.getByText("已保留自定义公告文件", { exact: true }).waitFor();
    assert.deepEqual(ruleSaves.slice(beforeRules), [{
      groupId, announcement: "交付时列出测试依据", conflictKeywords: ["删除数据", "直接发布"],
      reviewRules: [
        { mode: "agent", agentMemberId: "Codex", reviewerMemberId: "Claude Code" },
        { mode: "keyword", keyword: "数据库", reviewerMemberId: "Codex" },
        { mode: "all", reviewerMemberId: "Claude Code" },
      ],
    }]);
    groupRules.canEdit = false;
    await page.reload();
    await first.waitFor();
    await openRules(true);
    await rulesView.getByText("仅群创建者可修改规则。", { exact: true }).waitFor();
    assert.equal(await field("群公告").inputValue(), "交付时列出测试依据");
    assert.ok(await field("群公告").isDisabled());
    assert.equal(await rulesView.locator("select:enabled, input:enabled, textarea:enabled, button").count(), 0);
    assert.equal(await rulesView.getByRole("group").count(), 3);
    assert.equal(calls.includes("set_group_announcement_cmd"), false);
    if (!legacy) {
      // An obsolete reviewer cannot block a text-only update or silently disappear on save.
      const reviewer = reopenedProject.members.find(m => m.id === "Claude Code");
      reviewer.isActive = false;
      groupRules.canEdit = true;
      await page.reload();
      await first.waitFor();
      await openRules(true);
      await field("群公告").fill("只更新文字");
      const inactive = rulesView.getByRole("group", { name: "审查规则 1" }).getByLabel("审查人");
      assert.equal(await inactive.locator("option:checked").innerText(), "成员已不可用");
      assert.ok(await inactive.locator("option:checked").isDisabled());
      await field("冲突关键词").fill("新增限制");
      assert.ok(await rulesButton("保存群规则").isDisabled());
      await field("冲突关键词").fill("删除数据\n直接发布");
      await rulesButton("保存群规则").click();
      await rulesView.getByText("已保存群规则。", { exact: true }).waitFor();
      assert.deepEqual(ruleSaves.at(-1), { ...ruleSaves[beforeRules], announcement: "只更新文字" });
      reviewer.isActive = true;
      groupRules.canEdit = false;
    }
    // Conflict decisions must never expose legacy retry or normal failure actions.
    const beforeConflicts = queueActions.length;
    reopenedProject.queue = {
      pending: ["改写", "取消", "放行"].map((title, i) => ({
        ...queueItem("conflict" + i, (i === 0 ? `[引用消息 ${sourceId}]\n` : "") + title + "直接发布"),
        conflictKeywords: ["直接发布", "删除数据"],
      })),
      waiting: [],
    };
    reopenedProject.runs[0] = { ...reopenedProject.runs[0], id: "conflict0", status: "failed", startedAt: null };
    reopenedProject.messages[0].parentRunId = "conflict0";
    reopenedProject.runs[1] = {
      ...reopenedProject.runs[1], status: "awaiting_review", reviewStatus: "pending", errorMessage: "审查人不可用，请人工审查",
    };
    await page.reload();
    await second.getByText("审查人不可用，请人工审查", { exact: true }).waitFor();
    assert.equal(await first.getByRole("button", { name: /重试/ }).count(), 0);
    await manage.click();
    await row("改写直接发布").getByText("命中冲突关键词 · 直接发布、删除数据", { exact: true }).waitFor();
    assert.equal(await queue.getByRole("button", { name: /重试|跳过|更换 Agent|终止本次需求/ }).count(), 0);
    await act("改写直接发布", "修改指令");
    assert.equal(await queue.getByLabel("修改后的指令").inputValue(), "改写直接发布");
    await queue.getByLabel("修改后的指令").fill("只准备构建");
    await act("改写直接发布", "重新判断");
    await row("改写直接发布").waitFor({ state: "hidden" });
    await act("取消直接发布", "取消任务");
    await row("取消直接发布").waitFor({ state: "hidden" });
    assert.equal(await queue.getByRole("button", { name: "仅放行本次" }).count(), 0,
      "BR-101: an admin whose chat identity falls back to owner cannot grant a waiver");
    await queue.getByRole("button", { name: "关闭弹窗" }).click();
    await queue.waitFor({ state: "hidden" });
    groupRules.canEdit = true;
    await manage.click();
    await act("放行直接发布", "仅放行本次");
    await queue.waitFor({ state: "hidden" });
    assert.deepEqual(queueActions.slice(beforeConflicts), [
      { groupId, runId: "conflict0", action: "revise_conflict", instruction: `[引用消息 ${sourceId}]\n只准备构建` },
      { groupId, runId: "conflict1", action: "cancel_conflict" },
      { groupId, runId: "conflict2", action: "allow_conflict" },
    ]);
    // B11/B12: only server-projected feedback may identify an administrator decision.
    const beforeDecisions = humanReviews.length;
    const reviewRun = (id, status, agentMemberId = "Codex") => ({
      id, groupId, agentMemberId, status, outputMessageId: "out-" + id, rootMessageId: "earlier-request",
      reviewStatus: status === "awaiting_review" ? "pending" : status === "changes_requested" ? "rejected" : null,
      createdAt: 1, startedAt: 2, completedAt: 3, depth: 0,
    });
    const reviewLink = (round, feedback, decision = false) => ({
      originalRunId: "original-run", requesterMemberId: "owner", feedback, round, decision,
    });
    reopenedProject.reworks = {
      "original-run": reviewLink(0, ""),
      "decision-run": reviewLink(1, "管理员公开意见", true),
      "rework-run": reviewLink(3, "补齐 <i>测试记录</i>"),
    };
    reopenedProject.runs = [
      reviewRun("original-run", "changes_requested"),
      reviewRun("decision-run", "completed", "Claude Code"),
      { ...reviewRun("rework-run", "awaiting_review"), errorMessage: "已达到返工次数上限，请人工审查" },
    ];
    const privateLine = '!rework {"action":"rework","feedback":"原始决策内容"}';
    reopenedProject.messages = reopenedProject.runs.map((run, i) => ({
      id: run.outputMessageId, groupId, senderMemberId: run.agentMemberId, parentRunId: run.id,
      status: "completed", createdAt: i + 3,
      content: ["首次交付正文", JSON.stringify({ v: 1, parts: [
        { channel: "thinking", text: "内部推理内容" },
        { channel: "final", text: "私有草稿\n" + privateLine },
      ] }), "第三次交付正文"][i],
      hasThinking: i === 1, hasArtifact: i === 1,
    }));
    reopenedProject.messages.push({
      id: "orphan", groupId, senderMemberId: "Codex", status: "completed", createdAt: 7,
      content: "历史公开内容\n" + privateLine,
    });
    delete reopenedProject.queue;
    await page.reload();
    const latest = historical.filter({ hasText: "第三次交付正文" });
    await latest.waitFor();
    assert.doesNotMatch(await page.locator("body").innerText(), /!rework|原始决策内容|内部推理内容|私有草稿/);
    const decisionMessage = historical.filter({ hasText: "管理员公开意见" });
    await decisionMessage.getByText("管理员决策", { exact: true }).waitFor();
    assert.equal(await decisionMessage.getByRole("button", { name: /引用回复|交付结果|思考|分析与执行过程|工具日志/ }).count(), 0);
    await latest.getByText("第 3 次返工 · 上限 3 次", { exact: true }).waitFor();
    await latest.getByText("补齐 <i>测试记录</i>", { exact: true }).waitFor();
    assert.equal(await latest.locator("i").count(), 0);
    await latest.getByText("已达到返工次数上限，请人工审查", { exact: true }).waitFor();
    const originalLink = latest.getByRole("button", { name: "查看原运行" });
    if (!legacy) {
      assert.ok(await originalLink.evaluate(el => el.offsetHeight >= 44));
      const verdicts = latest.getByRole("button", { name: /通过审阅|要求修改/ });
      assert.equal(await verdicts.count(), 2);
      assert.ok(await verdicts.evaluateAll(nodes => nodes.every(el => el.offsetHeight >= 44 && el.offsetWidth >= 44)));
      assert.ok(await latest.evaluate(el => el.scrollWidth <= el.clientWidth));
    }
    await originalLink.click();
    const runDetails = page.locator(legacy ? ".run-details" : ".pv-root dialog");
    await runDetails.getByText("首次交付", { exact: true }).waitFor();
    assert.equal(await runDetails.getByRole("button", { name: /重试/ }).count(), 0);
    if (!legacy) await page.keyboard.press("Escape");
    await page.setViewportSize({ width: 1800, height: 980 });
    await selectRun(latest);
    await details.getByText("第 3 次返工 · 上限 3 次", { exact: true }).waitFor();
    const reviewChoice = latest.getByRole("button", { name: legacy ? "驳回" : /通过审阅/ });
    await reviewChoice.click();
    await reviewChoice.waitFor({ state: "hidden" });
    assert.deepEqual(humanReviews.slice(beforeDecisions), [
      { runId: "rework-run", decision: legacy ? "rejected" : "approved" },
    ]);
    // Do not offer hand edits of an administrator's decision while it is queued or executing.
    reopenedProject.reworks["next-decision"] = reviewLink(2, "", true);
    reopenedProject.queue = {
      pending: [],
      running: { runId: "next-decision", requesterMemberId: "owner", agentMemberId: "Claude Code", appended: [] },
      waiting: [
        { ...queueItem("jumped", "手动优先"), priority: true },
        { ...queueItem("decision", privateLine), reviewDecision: true },
        { ...queueItem("automatic", "补充返工说明"), reviewRework: true },
        queueItem("ordinary", "普通等待任务"),
      ],
    };
    await page.reload();
    await manage.click();
    const activeDecision = queue.getByRole("region", { name: "正在执行" });
    await activeDecision.getByText(/管理员决策/).first().waitFor();
    assert.equal(await activeDecision.getByRole("button", { name: /暂停任务|追加指令/ }).count(), 0);
    const pendingDecision = row("管理员决策");
    await pendingDecision.waitFor();
    assert.doesNotMatch(await queue.innerText(), /!rework|原始决策内容/);
    assert.equal(await pendingDecision.getByRole("button", { name: "修改指令" }).count(), 0);
    assert.ok(await pendingDecision.getByRole("button", { name: "上移" }).isDisabled());
    assert.ok(await pendingDecision.getByRole("button", { name: "下移" }).isEnabled());
    assert.ok(await row("普通等待任务").getByRole("button", { name: "上移" }).isDisabled());
    await queue.getByRole("button", { name: "关闭弹窗" }).click();
    await queue.waitFor({ state: "hidden" });
    delete reopenedProject.queue;
    delete reopenedProject.reworks;
    // BR-176–196. Both layouts must offer a real goal form, not a link back to chat.
    if (!legacy) await page.setViewportSize({ width: 390, height: 740 });
    versionBoard = { activeVersionId: "goal-bound", conflictVersionIds: [],
      versions: [projectVersion("old", "昔日版本", "released"), projectVersion("goal-bound", "本期目标版本")] };
    const goalTab = () => groupTabs.getByRole("button", { name: /目标/ }).click();
    await goalTab();
    await page.getByRole("heading", { name: /^(项目目标|目标与证据|目标)$/ }).first().waitFor();
    assert.equal(await button("新建目标").count(), 1, "BR-179: project users need a real goal creation entry");

    const goalStart = goalActions.length;
    const goalPage = page.getByRole("region", { name: "项目目标", exact: true });
    const goalButton = label => goalPage.getByRole("button", { name: label, exact: true });
    const goalCheck = label => goalPage.getByRole("checkbox", { name: label, exact: true });
    const newGoal = async title => {
      await goalButton("新建目标").click();
      await goalPage.getByLabel("目标内容", { exact: true }).fill(title);
      assert.equal(await goalCheck("自动推进").isChecked(), false);
      assert.equal(await goalCheck("绑定当前版本").isChecked(), false);
      assert.match(await goalPage.innerText(), /不设费用上限/);
    };
    const goalTitle = "离线验收标准";
    const goalStats = goalPage.getByRole("region", { name: "目标详情" });
    await newGoal(goalTitle);
    await goalCheck("逐轮确认").check();
    if (!legacy) {
      assert.ok(await goalPage.evaluate(el => el.scrollWidth <= el.clientWidth));
      assert.ok(await goalButton("创建草稿").evaluate(el => el.offsetHeight >= 44 && el.offsetWidth >= 44));
    }
    await goalButton("创建草稿").click();
    await goalButton("启动目标").waitFor();
    assert.equal(goalActions.length, goalStart + 1);
    const inputGoal = goalActions.at(-1).args.input;
    assert.equal(inputGoal.groupId, groupId);
    assert.equal(inputGoal.objective, goalTitle);
    assert.equal(inputGoal.versionId ?? null, null);
    assert.equal(inputGoal.autoAdvance, false);
    assert.equal(inputGoal.requireApprovalEachRound, true);
    assert.deepEqual(inputGoal.budget ?? noLimits, noLimits);
    assert.match(await goalStats.innerText(), /独立目标/);
    await goalButton("启动目标").click();
    await goalButton("暂停目标").click();
    await goalButton("恢复目标").click();
    const finishRound = async () => {
      await goalButton("推进一轮").click();
      await goalStats.getByText(/本轮执行中/).waitFor();
      assert.ok(await goalButton("推进一轮").isDisabled());
      assert.ok(await goalButton("暂停目标").isEnabled());
      finishGoalRound(goalRows[0]);
      await goalButton("刷新目标").click();
    };
    await finishRound();
    await goalButton("批准本轮").waitFor();
    assert.equal(await goalButton("通过终验").count(), 0);
    const goalPlan = goalStats.getByRole("region", { name: "管理员计划" });
    assert.equal(await goalPlan.count(), 1, "BR-184: show the administrator's plan and intended delegation");
    assert.match(await goalPlan.innerText(), /复查失败后调整离线验收步骤/);
    assert.match(await goalPlan.innerText(), /高优先级/);
    assert.match(await goalPlan.innerText(), /改派.*Codex/);
    assert.match(await goalPlan.innerText(), /批准本轮后/);
    const goalHistory = goalStats.locator("details").filter({ hasText: "计划与委派记录" });
    if (legacy) await page.setViewportSize({ width: 390, height: 740 });
    const toggleHistory = goalHistory.locator("summary");
    await toggleHistory.focus();
    await page.keyboard.press("Enter");
    await goalHistory.getByText("离线请求被拒绝", { exact: true }).waitFor();
    assert.match(await goalHistory.innerText(), /委派.*已移除成员/);
    assert.match(await goalHistory.innerText(), /普通优先级/);
    // WCAG AA, sampled from computed colors on the opaque plan surface.
    const planContrast = await goalPlan.evaluate(root => {
      function luminance(color) {
        const rgb = /^rgb\((\d+), (\d+), (\d+)\)$/.exec(color);
        if (!rgb) throw new Error("Expected an opaque sRGB color: " + color);
        const [r, g, b] = rgb.slice(1).map(value => Number(value) / 255)
          .map(x => x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4);
        return 0.2126 * r + 0.7152 * g + 0.0722 * b;
      }
      const bg = luminance(globalThis.getComputedStyle(root).backgroundColor);
      const ratio = color => {
        const fg = luminance(color);
        return (Math.max(fg, bg) + 0.05) / (Math.min(fg, bg) + 0.05);
      };
      const summary = globalThis.getComputedStyle(root.querySelector("summary"));
      return {
        text: Math.min(...Array.from(root.querySelectorAll("h3,p,strong,span,summary"),
          node => ratio(globalThis.getComputedStyle(node).color))),
        outline: ratio(summary.outlineColor), width: parseFloat(summary.outlineWidth),
      };
    });
    assert.ok(planContrast.text >= 4.5 && planContrast.outline >= 3 && planContrast.width >= 2,
      "Goal history contrast/focus " + JSON.stringify(planContrast));
    assert.doesNotMatch(await goalStats.innerText(), /private-|departed-id/);
    assert.ok(await goalPage.evaluate(el => el.scrollWidth <= el.clientWidth));
    assert.ok(await toggleHistory.evaluate(el => el.offsetHeight >= 44 && el.offsetWidth >= 44));
    await toggleHistory.click();
    if (legacy) await page.setViewportSize({ width: 1800, height: 980 });
    await goalButton("批准本轮").click();
    await goalPlan.getByText(/点击“推进一轮”/).waitFor();
    await finishRound();
    await goalButton("退回").waitFor();
    assert.equal(await goalButton("批准本轮").count(), 0);
    assert.match(await goalPlan.innerText(), /<img>成员公开回执/);
    assert.match(await goalStats.innerText(), /<img>第 2 轮验收/);
    assert.doesNotMatch(await goalStats.innerText(), /private-token|in-flight/);
    assert.equal(await goalStats.locator("img").count(), 0);
    await goalButton("退回").click();
    await goalStats.getByText(/本轮终验已退回/).waitFor();
    assert.deepEqual(goalActions.at(-1).args, {
      input: { goalId: goalRows[0].id, decisionId: "private-token-1", decision: "return" },
    });
    await goalButton("恢复目标").click();
    await finishRound();
    await goalButton("通过终验").click();
    await goalStats.getByText("已完成", { exact: true }).waitFor();
    assert.deepEqual(goalActions.at(-1).args, {
      input: { goalId: goalRows[0].id, decisionId: "private-token-2", decision: "accept" },
    });
    assert.match(await goalStats.innerText(), /<img>第 3 轮验收/);
    assert.match(await goalStats.innerText(), /<img>第 2 轮验收/, "Returned evidence remains in the round history");
    assert.equal(await goalButton("启动目标").count(), 0);
    assert.equal(await goalButton("通过终验").count(), 0);
    const boundTitle = "版本内验收";
    await newGoal(boundTitle);
    await goalCheck("绑定当前版本").check();
    await goalCheck("自动推进").check();
    await goalButton("创建草稿").click();
    await goalButton("启动目标").waitFor();
    assert.equal(goalActions.at(-1).args.input.versionId, "goal-bound");
    assert.equal(goalRows[0].autoAdvance, true);
    assert.match(await goalStats.innerText(), /本期目标版本/);
    const worker = { roundIndex: 0, memberId: "Codex", priority: "low", plan: "检查外部依赖" };
    Object.assign(goalRows[0], { status: "paused", pauseReason: "进程重新启动，请确认后继续",
      work: { plan: "重试下载", priority: "low", history: [
        { ...worker, action: "assign", status: "failed", summary: "网络不可用" },
        { ...worker, action: "retry", status: "cancelled", plan: "重试下载" },
      ] },
    });
    const beforeResume = goalActions.length;
    await page.reload();
    await goalTab();
    await goalStats.getByText(/进程重新启动/).waitFor();
    assert.match(await goalPlan.innerText(), /重试.*Codex.*已取消/);
    assert.match(await goalPlan.innerText(), /低优先级/);
    await toggleHistory.click();
    await goalHistory.getByText("网络不可用", { exact: true }).waitFor();
    assert.ok(await goalCheck("自动推进").isChecked());
    assert.equal(goalActions.length, beforeResume);
    versionBoard.activeVersionId = null;
    versionBoard.versions[1].status = "released";
    await goalButton("刷新目标").click();
    await goalStats.getByText(/绑定版本已失效/).waitFor();
    assert.ok(await goalButton("恢复目标").isDisabled());
    assert.equal(goalActions.length, beforeResume);
    await goalButton("终止目标").click();
    assert.equal(goalActions.length, beforeResume);
    await goalButton("确认终止").click();
    await goalStats.getByText("已停止", { exact: true }).waitFor();
    assert.equal(goalActions.at(-1).name, "abort_goal");
    if (!legacy) await page.setViewportSize({ width: 1800, height: 980 });
    // BR-191–193: chat asks, but only a decision against the current proposal can change an objective.
    const changesGoal = {
      id: "goal-from-chat", groupId, objective: "验证三个平台", status: "awaiting_acceptance", autoAdvance: true,
      budget: noLimits, createdAt: 2, startedAt: 2, requireApprovalEachRound: false,
      rounds: [{ index: 0, verdict: "goal_met", summary: "构建成功", finishedAt: 3, tokensUsed: 2, evidence: ["原构建记录"] }],
      acceptance: { roundIndex: 0, decisionId: "obsolete-ticket", evidence: ["原构建记录"] },
      brief: { criteria: "三套系统通过", constraints: "不访问外部服务", plan: "运行全量测试", history: [] },
    };
    goalRows.push(changesGoal);
    await goalButton("刷新目标").click();
    await goalPage.getByText("验证三个平台", { exact: true }).first().waitFor();
    await groupTabs.getByRole("button", { name: /协作/ }).click();
    versionBoard.activeVersionId = "for-chat";
    versionBoard.versions.push(projectVersion("for-chat", "后续验证版本"));
    const requestText = "这次只验证 Windows，先暂停。";
    await sendProject(requestText, requestText);
    assert.equal(projectRequests.at(-1).content, requestText);
    assert.deepEqual(projectRequests.at(-1).mentionMemberIds, []);
    const offer = { action: "pause", decisionId: "opaque-goal-ticket", canApply: true,
      objective: "仅验证 Windows", criteria: "安装包能离线启动", plan: "准备 <img> 本地安装包" };
    changesGoal.brief.proposal = offer;
    reopenedProject.messages.push({ id: "proposed", senderMemberId: "Claude Code", groupId,
      content: "已提出调整建议，到目标页确认。", status: "completed", createdAt: 123 });
    const changeRefresh = () => page.evaluate(id => window.emitChat({ groupId: id, kind: "refresh" }), groupId);
    await changeRefresh();
    await bubbles.filter({ hasText: "到目标页确认" }).waitFor();
    const changeLink = button("查看目标调整");
    await changeLink.waitFor({ timeout: 5000 });
    assert.equal(await changeLink.count(), 1, "BR-191: reach a pending change from the conversation");
    await page.setViewportSize({ width: 390, height: 740 });
    assert.ok(await changeLink.evaluate(el => el.offsetHeight >= 44 && el.offsetWidth >= 44));
    await changeLink.click();
    const proposalCard = goalStats.getByRole("region", { name: "待确认的调整" });
    await proposalCard.waitFor();
    const comparison = await proposalCard.innerText();
    for (const field of ["验证三个平台", "仅验证 Windows", "三套系统通过", "安装包能离线启动",
      "不访问外部服务", "运行全量测试", "准备 <img> 本地安装包", "旧终验", "暂停"]) assert.ok(comparison.includes(field));
    assert.doesNotMatch(await goalStats.innerText(), /opaque-goal-ticket|goal-from-chat|obsolete-ticket/);
    assert.equal(await proposalCard.locator("img").count(), 0);
    const adopt = goalButton("采纳调整");
    assert.ok(await proposalCard.evaluate(el => el.scrollWidth <= el.clientWidth));
    assert.ok(await adopt.evaluate(el => el.offsetWidth >= 44 && el.offsetHeight >= 44));
    const changeStart = goalActions.length;
    await holdResponse("decide_goal_change", offer.decisionId);
    await adopt.click();
    await waitForHeldResponse();
    assert.ok(await adopt.isDisabled());
    assert.ok(await goalButton("拒绝调整").isDisabled());
    await releaseResponse();
    await proposalCard.waitFor({ state: "hidden" });
    assert.equal(goalActions.length, changeStart + 1);
    assert.deepEqual(goalActions.at(-1).args.input, { goalId: changesGoal.id, decisionId: offer.decisionId, decision: "apply" });
    assert.equal(await goalButton("通过终验").count(), 0);
    await goalButton("恢复目标").waitFor();
    assert.ok(await goalCheck("自动推进").isChecked());
    assert.match(await goalStats.innerText(), /不访问外部服务/);
    assert.match(await goalStats.innerText(), /安装包能离线启动/);
    await goalStats.locator("summary").filter({ hasText: "调整历史" }).click();
    assert.match(await goalStats.innerText(), /三套系统通过/);
    assert.match(await goalStats.innerText(), /原构建记录/);
    changesGoal.brief.proposal = { action: "resume", decisionId: "someone-else", plan: "其他人提交恢复", canApply: false };
    await changeRefresh();
    await proposalCard.getByText("其他人提交恢复", { exact: true }).waitFor();
    assert.equal(await adopt.count(), 0, "Accepting another manager's proposal is forbidden");
    assert.match(await proposalCard.innerText(), /发起人确认/);
    await goalButton("拒绝调整").click();
    await proposalCard.waitFor({ state: "hidden" });
    assert.deepEqual(goalActions.at(-1).args.input, { goalId: changesGoal.id, decisionId: "someone-else", decision: "reject" });
    changesGoal.brief.proposal = { action: "abort", decisionId: "ending", plan: "终止剩余工作", canApply: true };
    await changeRefresh();
    await adopt.click();
    assert.equal(goalActions.length, changeStart + 2, "BR-193: adoption alone cannot terminate a goal");
    await goalButton("确认终止目标").waitFor();
    changesGoal.brief.proposal = { action: "abort", decisionId: "replacement", plan: "重新核对终止范围", canApply: true };
    await changeRefresh();
    await proposalCard.getByText("重新核对终止范围", { exact: true }).waitFor();
    assert.equal(await goalButton("确认终止目标").count(), 0, "A stale confirmation cannot terminate another proposal");
    await adopt.click();
    await goalButton("确认终止目标").click();
    await goalStats.getByText("已停止", { exact: true }).waitFor();
    assert.deepEqual(goalActions.at(-1).args.input, { goalId: changesGoal.id, decisionId: "replacement", decision: "apply" });
    await page.setViewportSize({ width: 1800, height: 980 });
    if (legacy) await page.locator('main.app-shell[data-left="open"]').waitFor();
    await holdResponse("list_goals", groupId);
    await goalButton("刷新目标").click();
    await waitForHeldResponse();
    await groupButton(destination.group.name).click();
    await goalTab();
    await goalPage.getByText(/还没有目标/).waitFor();
    await releaseResponse();
    assert.doesNotMatch(await page.locator("body").innerText(), /离线验收标准|版本内验收|通过离线构建|仅验证 Windows|本地安装包/);
    await groupButton(reopenedProject.group.name).click();
    await latest.waitFor();
    goalRows.length = 0;
    versionBoard = undefined;

    // B27b: search is group scoped and all mutations are reviewed through the administrator's chat.
    const knowledgeTab = groupTabs.getByRole("button", { name: "项目知识", exact: true });
    assert.equal(await knowledgeTab.count(), 1, "BR-208: both layouts need project knowledge access");
    const knowledgePage = page.getByRole("region", { name: "项目知识", exact: true });
    const knowButton = label => knowledgePage.getByRole("button", { name: label, exact: true });
    const knowledgeDialog = page.getByRole("dialog", { name: "项目知识请求", exact: true });
    const knowledgeInput = knowledgeDialog.getByLabel("请求内容", { exact: true });
    const knowledgeSend = knowledgeDialog.getByRole("button", { name: "发送到群聊" });
    const replyWords = ["新增", "修改", "删除"];
    const updateKnowledge = () => page.evaluate(id => window.emitChat({ groupId: id, kind: "refresh" }), groupId);
    const teamOwner = reopenedProject.members.find(m => m.id === "owner");
    delete teamOwner.authUserId;
    await updateKnowledge();
    await knowledgeTab.click();
    const knowledgeTitle = knowledgePage.getByText("离线部署", { exact: true });
    await knowledgeTitle.waitFor();
    await knowledgePage.getByText(/未绑定本群成员/).waitFor();
    assert.equal(await knowButton("请求新增").count(), 0);
    assert.equal(await knowledgePage.locator("img").count(), 0);
    assert.match(await knowledgePage.innerText(), /旧经验 <img> 仍可查/);
    assert.doesNotMatch(await knowledgePage.innerText(), /entry-internal|保存经验/);
    const oldAdmin = reopenedProject.group.adminMemberId;
    teamOwner.authUserId = "seed-user-root";
    reopenedProject.group.adminMemberId = null;
    await updateKnowledge();
    await knowledgePage.getByText(/暂无可用的管理员/).waitFor();
    await knowledgeTitle.waitFor();
    for (const word of replyWords) assert.equal(await knowButton("请求" + word).count(), 0);
    reopenedProject.group.adminMemberId = oldAdmin;
    await updateKnowledge();
    await knowButton("请求新增").waitFor();
    const knowledgeSearch = knowledgePage.getByLabel("搜索项目知识", { exact: true });
    await knowledgeSearch.fill("无匹配");
    await knowledgeSearch.press("Enter");
    await knowledgePage.getByText(/没有匹配/).waitFor();
    await knowledgeSearch.fill("上线");
    await knowButton("搜索").click();
    await knowledgeTitle.waitFor();
    assert.deepEqual(knowledgeReads.at(-1), { groupId, query: "上线", limit: 50 });
    if (!legacy) await page.setViewportSize({ width: 390, height: 740 });
    const beforeKnowledge = projectRequests.length;
    for (const [i, word] of replyWords.entries()) {
      if (i) await knowledgeTab.click();
      const ask = knowButton("请求" + word);
      await ask.click();
      await knowledgeInput.waitFor();
      assert.ok(await knowledgeSend.isDisabled());
      assert.ok(await knowledgePage.evaluate(el => el.scrollWidth <= el.clientWidth));
      assert.ok(await knowledgeDialog.evaluate(el => el.scrollWidth <= el.clientWidth));
      if (!legacy) assert.ok(await knowledgeSend.evaluate(el => el.offsetWidth >= 44 && el.offsetHeight >= 44));
      const body = "请" + word + "离线部署的配置说明，保留 @Codex 作为示例";
      await knowledgeInput.fill(body);
      assert.equal(projectRequests.length, beforeKnowledge + i);
      if (word === "新增") {
        versionBoard = { conflictVersionIds: [], activeVersionId: null };
        await knowledgeSend.click();
        await knowledgeDialog.getByText(/没有活动版本/).waitFor();
        versionBoard = undefined;
        assert.equal(await knowledgeInput.inputValue(), body);
        assert.equal(projectRequests.length, beforeKnowledge + i);
      }
      if (word === "修改") {
        knowledge.updatedAt++;
        await knowledgeSend.click();
        await knowledgeDialog.getByText(/条目已变化/).waitFor();
        assert.equal(projectRequests.length, beforeKnowledge + i);
        assert.equal(await knowledgeInput.inputValue(), body);
        await knowledgeDialog.getByRole("button", { name: "取消" }).click();
        await ask.click();
        await knowledgeInput.fill(body);
      }
      await knowledgeSend.click();
      await knowledgeDialog.waitFor({ state: "hidden" });
      const posted = bubbles.filter({ hasText: body });
      await posted.waitFor();
      assert.doesNotMatch(await posted.innerText(), /entry-internal/);
      const header = "请" + word + "项目知识" + (i ? " " + knowledge.id + " " + knowledge.updatedAt : "");
      assert.deepEqual(projectRequests.at(-1), {
        groupId, senderMemberId: "owner", content: header + "\n" + body, mentionMemberIds: [oldAdmin],
      });
    }
    await page.setViewportSize({ width: 1800, height: 980 });
    await knowledgeTab.click();
    await knowledgeTitle.waitFor();
    await holdResponse("query_experiences", groupId);
    await knowButton("搜索").click();
    await waitForHeldResponse();
    await groupButton(destination.group.name).click();
    await knowledgeTab.click();
    await knowledgePage.getByText(/暂无项目知识/).waitFor();
    await releaseResponse();
    assert.doesNotMatch(await knowledgePage.innerText(), /离线部署|旧经验/);
    assert.ok(!calls.includes("save_experience") && !calls.includes("delete_experience"));
    await groupButton(reopenedProject.group.name).click();
    await latest.waitFor();
    // B15: task history follows its persisted version, not the active version or list order.
    const ownershipStart = versionActions.length;
    const sentBeforeVersions = projectRequests.length;
    reopenedProject.members.find(m => m.id === "owner").authUserId = "seed-user-root";
    reopenedProject.versionBindings = { "rework-run": "released" };
    versionBoard = {
      versions: [projectVersion("released", "v0.1.0", "released"), projectVersion("other", "v0.3.0"), projectVersion("kept", "v0.2.0")],
      conflictVersionIds: ["other", "kept"], activeVersionId: null, canManage: false,
      adminMemberId: "Claude Code",
      waves: [{ id: "other-wave", groupId, versionId: "other", idx: 1, title: "历史任务", status: "ready", playState: "paused" }],
    };
    if (!legacy) await page.setViewportSize({ width: 390, height: 740 });
    await page.reload();
    await latest.waitFor();
    await latest.getByText("所属版本 · v0.1.0", { exact: true }).waitFor();
    const goDelivery = () => groupTabs.getByRole("button", { name: /交付/ }).click();
    const goChat = () => groupTabs.getByRole("button", { name: /协作/ }).click();
    const ownership = page.getByRole("region", { name: "项目版本" });
    const versionButton = name => ownership.getByRole("button", { name, exact: true });
    const waitDraft = async (draft, reason) => {
      await composer.fill(draft);
      await composer.press("Enter");
      await page.getByRole("alert").filter({ hasText: reason }).waitFor();
      assert.equal(await composer.inputValue(), draft);
      assert.equal(await button("暂存需求").count(), reason === "没有活动版本" ? 1 : 0, "Saving a private waiting request requires an empty post-release gap");
      await button("前往版本").click();
      await ownership.waitFor();
    };
    await goDelivery();
    await ownership.getByText("待选择当前版本", { exact: true }).waitFor();
    assert.equal(await versionButton("确认当前版本").count(), 0);
    assert.equal(await versionButton("新建版本").count(), 0);
    versionBoard.canManage = true;
    await page.reload();
    await latest.waitFor();
    await waitDraft("先选定一个版本", "多个未发布版本");
    const chooseVersion = ownership.getByLabel("选择当前版本", { exact: true });
    await chooseVersion.waitFor();
    assert.equal(await chooseVersion.inputValue(), "", "Never guess which legacy version should be active");
    assert.ok(await versionButton("确认当前版本").isDisabled());
    assert.deepEqual(await chooseVersion.locator("option").allTextContents(), ["请选择", "v0.3.0", "v0.2.0"]);
    await chooseVersion.selectOption("kept");
    assert.ok(await ownership.getByText(/其余版本.*只读历史/).isVisible());
    assert.equal(versionActions.length, ownershipStart);
    if (!legacy) assert.ok(await versionButton("确认当前版本").evaluate(el => el.offsetHeight >= 44));
    await versionButton("确认当前版本").click();
    await ownership.getByText("当前版本 · v0.2.0", { exact: true }).waitFor();
    assert.equal(await versionButton("新建版本").count(), 0);
    assert.equal(await page.getByText("历史任务", { exact: true }).count(), 0);
    await versionButton("保存 Roadmap").waitFor();
    await versionButton("查看版本 v0.3.0").click();
    const detail = page.getByRole("region", { name: "版本详情" });
    await detail.getByText(/历史任务/).waitFor();
    assert.equal(await detail.getByRole("button").count(), 0);
    assert.equal(await detail.getByLabel("名称", { exact: true }).inputValue(), "v0.3.0");
    assert.ok(await detail.getByLabel("名称", { exact: true }).isDisabled());
    await versionButton("查看版本 v0.1.0").click();
    await detail.getByText("已发布", { exact: true }).waitFor();
    assert.equal(await detail.getByRole("button").count(), 0);
    assert.ok(await ownership.evaluate(el => el.scrollWidth <= el.clientWidth));
    await goChat();
    await latest.getByText("所属版本 · v0.1.0", { exact: true }).waitFor();
    assert.equal(await composer.inputValue(), "先选定一个版本");
    // The release is irreversible. A fresh version only appears after an explicit creation.
    versionBoard.versions.find(v => v.id === "kept").status = "awaiting_release";
    await goDelivery();
    await ownership.getByText("待发布", { exact: true }).first().waitFor();
    await versionButton("保存 Roadmap").waitFor();
    assert.equal(await versionButton("标记已发布").count(), 0, "Legacy release status alone never authorizes publishing");
    const acceptance = ownership.getByRole("region", { name: "版本验收" });
    const approveRelease = versionButton("通过终验");
    const rejectRelease = versionButton("驳回终验");
    const recheckRelease = versionButton("重新预验收");
    const release = versionButton("标记已发布");
    await versionButton("发起预验收").click();
    await acceptance.getByText("管理员预验收中", { exact: true }).waitFor();
    assert.deepEqual(acceptanceCalls.at(-1), { versionId: "kept", input: { action: "recheck", senderMemberId: "owner" } });
    assert.equal(await approveRelease.count(), 0);
    Object.assign(versionBoard.acceptance.at(-1), { status: "pending", reason: "旧版复核通过" });
    await versionButton("刷新进度").click();
    await approveRelease.click();
    await release.waitFor();
    assert.equal(versionActions.length, ownershipStart + 1, "Final acceptance must not publish a version");
    await release.click();
    await ownership.getByText(/发布后.*永久锁定/).waitFor();
    assert.equal(versionActions.length, ownershipStart + 1);
    await versionButton("确认发布").click();
    await ownership.getByText("暂无活动版本", { exact: true }).waitFor();
    await goChat();
    await waitDraft("发布后补充需求", "没有活动版本");
    assert.equal(await versionButton("导入版本").count(), 0, "A workspace without Git must not offer Git import");
    await ownership.getByLabel("版本名称", { exact: true }).fill("v0.4.0");
    await versionButton("新建版本").click();
    await ownership.getByText("当前版本 · v0.4.0", { exact: true }).waitFor();
    assert.equal(projectRequests.length, sentBeforeVersions, "Never replay a blocked request without a new Send");
    assert.deepEqual(versionActions.slice(ownershipStart).map(action => action.name),
      ["select_current_version", "release_version", "create_project_version"]);
    assert.deepEqual(versionActions[ownershipStart].args, { groupId, versionId: "kept" });
    assert.equal(versionActions.at(-1).args.input.groupId, groupId);
    assert.equal(versionActions.at(-1).args.input.requesterMemberId, "owner");
    await goChat();
    await composer.waitFor();
    assert.equal(await composer.inputValue(), "发布后补充需求");
    await composer.press("Enter");
    await bubbles.filter({ hasText: "发布后补充需求" }).waitFor();
    assert.equal(projectRequests.length, sentBeforeVersions + 1);
    // Ordinary members see evidence without the controls to change it.
    const gitStart = gitCalls.length;
    const suggestionStart = versionActions.length;
    versionBoard.git = { isGitRepo: true, headSha: commitSha, tags: [], recentCommits: [] };
    versionBoard.gitBindings = { kept: { kind: "tag", value: "previous", sha: "e".repeat(40) } };
    versionBoard.nextSuggestion = { versionId: "manual", runId: "advice", name: "v0.5.0", reason: "集中验证下一批需求" };
    versionBoard.canManage = false;
    await goDelivery();
    const gitPanel = ownership.getByRole("region", { name: "Git 关联" });
    const gitValue = gitPanel.getByLabel("引用值", { exact: true });
    const gitKind = gitPanel.getByLabel("引用类型", { exact: true });
    const suggestion = ownership.getByRole("region", { name: "下一版本建议" });
    await suggestion.getByText("集中验证下一批需求", { exact: true }).waitFor();
    await gitPanel.waitFor();
    assert.equal(await versionButton("采用建议并新建").count(), 0);
    assert.equal(await gitValue.count(), 0);
    versionBoard.canManage = true;
    await goChat();
    await goDelivery();
    await gitValue.waitFor();
    assert.equal(await versionButton("采用建议并新建").count(), 0);
    assert.deepEqual(await gitKind.locator("option").allTextContents(), ["标签", "本地分支", "提交号"]);
    await gitValue.fill("missing");
    await versionButton("预览提交").click();
    await gitPanel.getByRole("alert").filter({ hasText: "找不到对应的 Git 引用" }).waitFor();
    assert.equal(await versionButton("确认关联").count(), 0);
    await holdResponse("preview_version_git", "manual");
    await gitValue.fill("v0.4.0");
    await versionButton("预览提交").click();
    await waitForHeldResponse();
    await versionButton("查看版本 v0.2.0").click();
    await gitPanel.getByText("e".repeat(40), { exact: true }).waitFor();
    assert.equal(await versionButton("解除关联").count(), 0);
    assert.equal(await gitValue.count(), 0);
    await versionButton("查看版本 v0.4.0").click();
    await releaseResponse();
    assert.equal(await versionButton("确认关联").count(), 0, "Discard old previews after version switches");
    await gitKind.selectOption("commit");
    await gitValue.fill(commitSha);
    await versionButton("预览提交").click();
    await gitPanel.getByText(commitSha, { exact: true }).waitFor();
    await gitValue.fill("changed");
    assert.equal(await versionButton("确认关联").count(), 0, "Editing an input invalidates the preview");
    await gitKind.selectOption("branch");
    await gitValue.fill("release/next");
    await versionButton("预览提交").click();
    await versionButton("确认关联").waitFor();
    assert.deepEqual(gitCalls.slice(gitStart).map(call => call.args.kind), ["tag", "commit", "branch"]);
    await versionButton("复制提交号").click();
    await page.waitForFunction(sha => globalThis.copied === sha, commitSha);
    assert.ok(await gitPanel.evaluate(el => el.scrollWidth <= el.clientWidth));
    if (!legacy) assert.ok(await versionButton("确认关联").evaluate(el => el.offsetHeight >= 44));
    await versionButton("确认关联").click();
    await gitPanel.getByText("release/next", { exact: true }).waitFor();
    assert.deepEqual(gitCalls.at(-1).args, { versionId: "manual", binding: gitCalls.at(-2).preview });
    await versionButton("解除关联").click();
    assert.equal(gitCalls.length, gitStart + 4);
    await versionButton("确认解绑").click();
    await gitPanel.getByText("未关联", { exact: true }).waitFor();
    assert.deepEqual(gitCalls.at(-1).args, { versionId: "manual", binding: null });
    await goChat();
    versionBoard.versions.find(v => v.id === "manual").status = "released";
    versionBoard.activeVersionId = null;
    await goDelivery();
    await versionButton("采用建议并新建").waitFor();
    await versionButton("暂时忽略").click();
    assert.equal(await suggestion.count(), 0);
    await ownership.getByLabel("版本名称", { exact: true }).fill("v0.6.0");
    assert.equal(versionActions.length, suggestionStart, "A suggestion never dispatches on its own");
    await goChat();
    await goDelivery();
    await versionButton("采用建议并新建").click();
    await ownership.getByText("当前版本 · v0.5.0", { exact: true }).waitFor();
    assert.equal(await suggestion.count(), 0);
    assert.deepEqual(versionActions.slice(suggestionStart), [
      { name: "accept_version_suggestion", args: { groupId, runId: "advice" } },
    ]);
    assert.equal(projectRequests.length, sentBeforeVersions + 1);
    // A legacy Wave row cannot authorize execution of a planning version.
    await goChat();
    versionBoard.waves = [{ id: "legacy", groupId, versionId: "adopted", idx: 1, title: "未获批准的历史项",
      status: "pending", phase: "assign", playState: "paused" }];
    await goDelivery();
    await ownership.getByText("当前版本 · v0.5.0", { exact: true }).waitFor();
    await versionButton("保存 Roadmap").waitFor();
    assert.equal(await versionButton("下一阶段").count(), 0, "Planning Waves cannot advance before approval");
    assert.equal(await ownership.getByTitle("播放", { exact: true }).count(), 0);
    assert.equal(await versionButton("批准路线图").count(), 0);
    const reviewStart = roadmapCalls.length;
    versionBoard.waves = [];
    await versionButton("刷新进度").click();
    await versionButton("开始 Ask").click();
    await composer.waitFor();
    await goDelivery();
    const clarification = ownership.getByRole("region", { name: "需求澄清" });
    await clarification.getByText("面向哪些用户？", { exact: true }).waitFor();
    await clarification.getByText("如何验证？", { exact: true }).waitFor();
    await versionButton("退出 Ask").click();
    await clarification.getByText(/放弃.*建议/).waitFor();
    assert.equal(roadmapCalls.length, reviewStart + 1);
    await versionButton("确认退出").click();
    await versionButton("开始 Ask").click();
    await composer.waitFor();
    await goDelivery();
    await clarification.waitFor();
    const what = ownership.getByLabel("What", { exact: true });
    const oneLiner = ownership.getByLabel("一句话", { exact: true });
    const save = versionButton("保存 Roadmap");
    const approve = versionButton("批准路线图");
    const play = versionButton("开始执行");
    await what.fill("保留人工输入");
    const publishDraft = async (runId, text) => {
      versionBoard.clarification.draft = { runId, what: text, who: "开发组", how: "离线验证", oneLiner: "初步计划" };
      reopenedProject.runs.push({ ...reopenedProject.runs[0], id: runId, groupId, status: "completed",
        agentMemberId: "Claude Code", reviewStatus: null, outputMessageId: null });
      await page.evaluate(groupId => globalThis.emitChat({ groupId, kind: "refresh" }), groupId);
      await clarification.getByText(text, { exact: true }).waitFor();
    };
    await publishDraft("draft1", "管理员第一稿");
    assert.equal(await what.inputValue(), "保留人工输入");
    assert.ok(await save.isDisabled());
    assert.equal(await approve.count(), 0);
    assert.equal(await play.count(), 0);
    await versionButton("载入初稿").click();
    assert.equal(await what.inputValue(), "管理员第一稿");
    await oneLiner.fill("我补充的内容");
    await versionButton("查看版本 v0.1.0").click();
    assert.equal(await clarification.count(), 0);
    await versionButton("查看版本 v0.5.0").click();
    assert.equal(await oneLiner.inputValue(), "我补充的内容");
    await goChat();
    await goDelivery();
    await clarification.waitFor();
    assert.equal(await oneLiner.inputValue(), "我补充的内容");
    await publishDraft("draft2", "管理员第二稿");
    assert.equal(await oneLiner.inputValue(), "我补充的内容");
    assert.ok(await save.isDisabled(), "A new draft invalidates the earlier review");
    if (!legacy) {
      assert.ok(await clarification.evaluate(el => el.scrollWidth <= el.clientWidth));
      assert.ok(await versionButton("载入初稿").evaluate(el => el.offsetHeight >= 44));
    }
    await versionButton(legacy ? "保留原文" : "载入初稿").click();
    assert.equal(await what.inputValue(), legacy ? "管理员第一稿" : "管理员第二稿");
    await oneLiner.fill("用户最终修订");
    failRoadmap = true;
    await save.click();
    await page.getByText(/保存失败，请重试/).first().waitFor();
    assert.equal(await oneLiner.inputValue(), "用户最终修订");
    failRoadmap = false;
    await save.click();
    await approve.waitFor();
    const saved = roadmapCalls.at(-1).args.input;
    assert.equal(saved.reviewedDraftRunId, "draft2");
    assert.equal(saved.oneLiner, "用户最终修订");
    assert.equal(saved.what, legacy ? "管理员第一稿" : "管理员第二稿");
    assert.equal(await play.count(), 0);
    assert.equal((await page.getByText(/保存失败，请重试/).count()), 0, "Clear the prior error after a successful retry");
    await approve.click();
    await play.waitFor();
    assert.equal(await versionButton("下一阶段").count(), 0, "Wave acceptance belongs to the administrator, never to a manual advance button");
    assert.equal(await ownership.getByTitle("播放", { exact: true }).count(), 0, "Only the complete plan can be started");
    assert.equal(await approve.count(), 0);
    await what.fill("已批准后调整");
    assert.ok(await play.isDisabled());
    await save.click();
    await play.click();
    const progress = ownership.getByRole("region", { name: "Wave 进度" });
    const pauseWave = versionButton("暂停执行");
    const resumeWave = versionButton("继续执行");
    await progress.getByText("管理员规划中", { exact: true }).waitFor();
    assert.equal(await play.count(), 0);
    assert.deepEqual(roadmapCalls.slice(reviewStart).map(item => item.name), [
      "start_version_ask", "cancel_version_ask", "start_version_ask", "update_version_roadmap",
      "update_version_roadmap", "approve_version_waves", "update_version_roadmap", "play_version",
    ]);
    // B17: all task and acceptance data is server-projected; never advance a Wave from the UI.
    const waveStart = roadmapCalls.length;
    const firstWave = versionBoard.waves[0];
    const firstPlan = versionBoard.waveProgress[0];
    const firstRound = progress.getByRole("article", { name: "第 1 轮", exact: true });
    const syncWave = async id => {
      reopenedProject.runs.push({ ...reopenedProject.runs[0], id, groupId, status: "completed",
        agentMemberId: "Claude Code", reviewStatus: null, outputMessageId: null });
      await page.evaluate(groupId => globalThis.emitChat({ groupId, kind: "refresh" }), groupId);
    };
    await what.fill("保留执行期间的本地修改");
    Object.assign(firstPlan, {
      stage: "work", runId: "task-2", tasks: [
        { memberId: "Codex", instruction: "实现离线缓存", status: "completed", runId: "task-1" },
        { memberId: "Claude Code", instruction: "测试离线缓存" + "a".repeat(110), status: "awaiting_review", runId: "task-2" },
      ],
    });
    firstWave.title = "离线可用";
    await syncWave("wave-work");
    await firstRound.getByText("已完成 1 / 2 项", { exact: true }).waitFor();
    assert.match(await firstRound.innerText(), /Codex.*已完成[\s\S]*实现离线缓存[\s\S]*Claude Code.*待审查[\s\S]*测试离线缓存/);
    assert.equal(await what.inputValue(), "保留执行期间的本地修改");
    assert.equal(await versionButton("下一阶段").count(), 0);
    if (!legacy) {
      assert.ok(await firstRound.evaluate(el => el.scrollWidth <= el.clientWidth));
      assert.ok(await pauseWave.evaluate(el => el.offsetWidth >= 44 && el.offsetHeight >= 44));
    }
    await pauseWave.click();
    await resumeWave.waitFor();
    assert.ok(await resumeWave.isDisabled(), "Require saving the edited roadmap before resuming");
    firstPlan.tasks[1].status = "completed";
    firstPlan.stage = "check";
    firstPlan.reason = "等待核对缓存范围";
    await syncWave("wave-on-hold");
    await firstRound.getByText("已完成 2 / 2 项", { exact: true }).waitFor();
    assert.ok(await resumeWave.isVisible());
    await save.click();
    await resumeWave.click();
    await firstRound.getByText("管理员验收中", { exact: true }).waitFor();
    firstPlan.reason = "验收驳回，请补充缺少的断言";
    firstPlan.stage = "plan";
    Object.assign(firstWave, { status: "paused", playState: "paused" });
    await syncWave("wave-rejected");
    await firstRound.getByText(firstPlan.reason, { exact: true }).waitFor();
    await resumeWave.click();
    await pauseWave.waitFor();
    assert.deepEqual(roadmapCalls.slice(waveStart).map(item => item.name), [
      "pause_version", "update_version_roadmap", "play_version", "play_version",
    ]);
    Object.assign(firstWave, { status: "done", playState: "paused" });
    Object.assign(firstPlan, { stage: "done", reason: "离线验收通过" });
    versionBoard.waves.push({ ...firstWave, id: "wave-two", title: "独立核验", idx: 2, playState: "playing", status: "running" });
    versionBoard.waveProgress.push({ waveId: "wave-two", stage: "plan", tasks: [], reason: "", runId: "plan-two" });
    await syncWave("wave-next");
    const secondRound = progress.getByRole("article", { name: "第 2 轮", exact: true });
    await secondRound.getByText("管理员规划中", { exact: true }).waitFor();
    await versionButton("定位当前轮").click();
    assert.ok(await secondRound.evaluate(el => document.activeElement === el));
    assert.ok(await firstRound.getByText("离线验收通过", { exact: true }).isVisible());
    await versionButton("查看版本 v0.1.0").click();
    assert.equal(await secondRound.count(), 0);
    assert.equal(await pauseWave.count(), 0);
    await versionButton("查看版本 v0.5.0").click();
    assert.ok(await pauseWave.isVisible());
    versionBoard.canManage = false;
    await versionButton("刷新进度").click();
    await pauseWave.waitFor({ state: "hidden" });
    assert.ok(await secondRound.isVisible());
    versionBoard.canManage = true;
    versionBoard.versions[0].status = "awaiting_acceptance";
    Object.assign(versionBoard.waves[1], { status: "done", playState: "paused" });
    Object.assign(versionBoard.waveProgress[1], { stage: "done", reason: "全部通过" });
    const precheck = acceptanceRecord(versionBoard.versions[0], "auto-report", "checking");
    versionBoard.acceptance.push(precheck);
    await syncWave("wave-complete");
    await secondRound.getByText("全部通过", { exact: true }).waitFor();
    await ownership.getByText("待版本验收", { exact: true }).first().waitFor();
    assert.equal(await ownership.getByRole("button", { name: /标记已发布|开始执行|暂停执行|继续执行|下一阶段/ }).count(), 0);
    assert.equal(roadmapCalls.length, waveStart + 4, "No execution, release or approval on refresh");
    await versionButton("返回协作").click();
    await composer.waitFor();
    await goDelivery();
    // B18: the server issues each report. Final decisions are scoped to that report, not just its version.
    await acceptance.getByText("管理员预验收中", { exact: true }).waitFor();
    assert.equal(await approveRelease.count(), 0);
    assert.equal(await release.count(), 0);
    await acceptance.getByText("仍有未完成需求", { exact: true }).waitFor();
    assert.match(await acceptance.innerText(), /需求完成.*2 \/ 3/);
    assert.match(await acceptance.innerText(), /已知耗时.*0 毫秒.*1 次未提供/);
    assert.match(await acceptance.innerText(), /Token.*未提供.*5 次未提供/);
    assert.match(await acceptance.innerText(), /已截断/);
    await acceptance.getByText("交付证据", { exact: true }).click();
    await acceptance.getByText("src/native.ts", { exact: true }).waitFor();
    const reportText = await acceptance.innerText();
    assert.match(reportText, /执行器采集[\s\S]*native.zip[\s\S]*Agent 自报[\s\S]*<strong>agent<\/strong>[\s\S]*agent.zip/);
    assert.doesNotMatch(reportText, /server-only-id|auto-report/);
    assert.ok(await acceptance.evaluate(el => el.scrollWidth <= el.clientWidth));
    Object.assign(precheck, { status: "blocked", reason: "离线测试失败" });
    await syncWave("blocked-precheck");
    await acceptance.getByText("离线测试失败", { exact: true }).waitFor();
    assert.equal(await approveRelease.count(), 0);
    failAcceptance = true;
    await recheckRelease.click();
    await acceptance.getByRole("alert").filter({ hasText: "预验收请求失败" }).waitFor();
    failAcceptance = false;
    await recheckRelease.click();
    await acceptance.getByText("管理员预验收中", { exact: true }).waitFor();
    assert.equal(acceptanceCalls.at(-1).input.reportId, "auto-report");
    const prechecked = versionBoard.acceptance.at(-1);
    Object.assign(prechecked, { status: "pending", reason: "管理员预验收通过", issues: ["有一项遗留"], risks: ["建议手动验证"] });
    versionBoard.canManage = false;
    await syncWave("member-view");
    await acceptance.getByText("有一项遗留", { exact: true }).waitFor();
    assert.equal(await approveRelease.count(), 0);
    assert.equal(await rejectRelease.count(), 0);
    versionBoard.canManage = true;
    await versionButton("刷新进度").click();
    await rejectRelease.click();
    const rejectReason = acceptance.getByLabel("驳回原因", { exact: true });
    const confirmRejection = versionButton("确认驳回");
    await rejectReason.fill("   ");
    assert.ok(await confirmRejection.isDisabled());
    await rejectReason.fill("必须补测离线");
    await confirmRejection.click();
    await acceptance.getByText("必须补测离线", { exact: true }).waitFor();
    assert.equal(await release.count(), 0);
    assert.equal(acceptanceCalls.at(-1).input.reportId, prechecked.reportId);
    await recheckRelease.click();
    await acceptance.getByText("管理员预验收中", { exact: true }).waitFor();
    Object.assign(versionBoard.acceptance.at(-1), { status: "pending", reason: "补测通过" });
    await syncWave("precheck-again");
    await approveRelease.click();
    await release.waitFor();
    await what.fill("终验后的路线图修改");
    assert.ok(await release.isDisabled());
    await save.click();
    await acceptance.getByText("路线图发生变化", { exact: true }).waitFor();
    assert.equal(await release.count(), 0);
    assert.equal(await approve.count(), 0);
    await recheckRelease.click();
    await acceptance.getByText("管理员预验收中", { exact: true }).waitFor();
    Object.assign(versionBoard.acceptance.at(-1), { status: "pending", reason: "最新报告复核通过" });
    await syncWave("precheck-latest");
    await approveRelease.waitFor();
    if (!legacy) assert.ok(await approveRelease.evaluate(el => el.offsetWidth >= 44 && el.offsetHeight >= 44));
    await approveRelease.click();
    await release.click();
    await versionButton("确认发布").click();
    await ownership.getByText("暂无活动版本", { exact: true }).waitFor();
    await versionButton("查看版本 v0.5.0").click();
    await acceptance.getByText("最新报告复核通过", { exact: true }).waitFor();
    assert.equal(await acceptance.getByRole("button").count(), 0, "Published reports are read-only");
    await goChat();
    await composer.waitFor();
    // A private request keeps the exact rejected input, including its reference and ordered mentions.
    reopenedProject.runs = [];
    reopenedProject.messages = [{ id: sourceId, groupId, senderMemberId: "Codex", content: "已核对上一版本", createdAt: 1, status: "completed" }];
    versionBoard.canManage = false;
    await page.reload();
    await reply.click();
    const heldText = "@Claude Code @Codex  为下一版补全检查";
    const waitingAt = waitingCalls.length;
    const savePrivate = button("暂存需求");
    const waitingTrigger = page.getByRole("button", { name: /待发送需求 ·/ });
    const privateDialog = page.getByRole("dialog", { name: "待发送需求" });
    const waitingButton = name => privateDialog.getByRole("button", { name, exact: true });
    const stage = async content => {
      await composer.fill(content);
      await composer.press("Enter");
      await savePrivate.waitFor();
      await savePrivate.click();
    };
    await holdResponse("save_waiting_request", groupId);
    await stage(heldText);
    await waitForHeldResponse();
    await composer.fill("暂存期间的新草稿");
    await releaseResponse();
    await waitingTrigger.waitFor();
    assert.equal(await composer.inputValue(), "暂存期间的新草稿");
    assert.deepEqual(waitingCalls[waitingAt].args, { groupId, input: {
      senderMemberId: "owner", content: "[引用消息 " + sourceId + "]\n" + heldText, mentionMemberIds: ["Claude Code", "Codex"],
    } });
    assert.equal(reopenedProject.messages.length, 1, "Saving does not send to the group");
    if (await button("取消引用").count()) await button("取消引用").click();
    if (legacy) await page.evaluate(id => globalThis.localStorage.setItem("lp.composer." + id, "准备撤销的需求"), groupId);
    await stage("准备撤销的需求");
    await page.getByRole("button", { name: "待发送需求 · 2" }).waitFor();
    assert.equal(await composer.inputValue(), "");
    await page.reload();
    await waitingTrigger.waitFor();
    assert.equal(await composer.inputValue(), "", "The saved request must not reappear as an unsent draft");
    await waitingTrigger.click();
    await privateDialog.getByText(/准备撤销的需求/).waitFor();
    assert.doesNotMatch(await privateDialog.innerText(), /另一个群的私有内容|其他人的私有内容|source-reply/);
    assert.match(await privateDialog.innerText(), /引用 Codex 的消息/);
    assert.match(await privateDialog.innerText(), /Claude Code → Codex/);
    assert.equal(await waitingButton("确认发送").count(), 0);
    assert.ok(await privateDialog.evaluate(el => el.scrollWidth <= el.clientWidth));
    await privateDialog.getByRole("article").filter({ hasText: "准备撤销的需求" }).getByRole("button", { name: "撤销暂存" }).click();
    await waitingButton("确认撤销").click();
    await privateDialog.getByText(/准备撤销的需求/).waitFor({ state: "hidden" });
    assert.equal(privateRequests.length, 1);
    assert.equal(reopenedProject.messages.length, 1);
    await waitingButton("关闭弹窗").click();
    // An unlinked platform administrator cannot impersonate the group owner.
    const author = reopenedProject.members.find(m => m.id === "owner");
    author.authUserId = "other-user";
    const listsBefore = calls.filter(name => name === "list_waiting_requests").length;
    await page.reload();
    // On reload the shell can mount before this group's history and editor.
    await bubbles.filter({ hasText: "已核对上一版本" }).waitFor();
    await composer.click();
    const sendsBefore = calls.filter(name => name === "send_message").length;
    await composer.fill("无本人身份");
    assert.equal(await composer.inputValue(), "无本人身份");
    await composer.press("Enter");
    await page.getByRole("alert").filter({ hasText: "没有活动版本" }).waitFor();
    assert.equal(calls.filter(name => name === "send_message").length, sendsBefore + 1);
    assert.equal(await waitingTrigger.count(), 0);
    assert.equal(await savePrivate.count(), 0);
    assert.equal(calls.filter(name => name === "list_waiting_requests").length, listsBefore);
    author.authUserId = "seed-user-root";
    await page.reload();
    await waitingTrigger.waitFor();
    // A late list response for A cannot appear in B.
    await page.setViewportSize({ width: 1800, height: 980 });
    await holdResponse("list_waiting_requests", groupId);
    await waitingTrigger.click();
    await waitForHeldResponse();
    await waitingButton("关闭弹窗").click();
    destination.members[0].authUserId = "seed-user-root";
    await groupButton(destination.group.name).click();
    await inDestination.waitFor();
    await releaseResponse();
    assert.equal(await waitingTrigger.count(), 0);
    assert.equal(await privateDialog.count(), 0);
    await groupButton(reopenedProject.group.name).click();
    await waitingTrigger.waitFor();
    if (!legacy) await page.setViewportSize({ width: 390, height: 740 });
    const nextVersion = (id, name) => {
      versionBoard.versions.unshift(projectVersion(id, name));
      versionBoard.activeVersionId = id;
    };
    nextVersion("new-1", "v0.6.0");
    versionBoard.versions[0].status = "asking";
    await waitingTrigger.click();
    await privateDialog.getByText(/目标版本.*v0.6.0/).waitFor();
    assert.equal(await waitingButton("确认发送").count(), 0, "An active clarification session cannot receive a waiting request");
    versionBoard.versions[0].status = "planning";
    await waitingButton("刷新版本").click();
    await waitingButton("确认发送").waitFor();
    assert.equal(privateRequests.length, 1);
    versionBoard.versions[0].status = "released";
    nextVersion("new-2", "v0.7.0");
    const confirmSend = waitingButton("确认发送");
    await confirmSend.click();
    await privateDialog.getByRole("alert").filter({ hasText: "当前版本已变更" }).waitFor();
    assert.equal(privateRequests.length, 1);
    await waitingButton("刷新版本").click();
    await privateDialog.getByText(/目标版本.*v0.7.0/).waitFor();
    const waitingId = privateRequests[0].id;
    if (!legacy) assert.ok(await confirmSend.evaluate(el => el.offsetHeight >= 44 && el.offsetWidth >= 44));
    await holdResponse("send_waiting_request", groupId);
    await confirmSend.evaluate(el => { el.click(); el.click(); });
    await waitForHeldResponse();
    await releaseResponse();
    await privateDialog.waitFor({ state: "hidden" });
    await bubbles.filter({ hasText: "为下一版补全检查" }).waitFor();
    assert.deepEqual(waitingCalls.slice(waitingAt).map(call => call.name), [
      "save_waiting_request", "save_waiting_request", "remove_waiting_request", "send_waiting_request", "send_waiting_request",
    ]);
    assert.deepEqual(waitingCalls.at(-1).args, { id: waitingId, groupId, versionId: "new-2" });
    assert.equal(privateRequests.length, 0);
    assert.equal(reopenedProject.messages.length, 2);
    versionBoard.inheritances = [
      { versionId: "new-1", sourceVersionId: "adopted", sourceName: "v0.5.0", decisions: ["旧版决策"], openIssues: [], nextSteps: [], handoffs: [] },
      { versionId: "new-2", sourceVersionId: "new-1", sourceName: "v0.6.0", decisions: ["离线优先"], openIssues: [],
        nextSteps: ["测试断网重连"], handoffs: [{ sourceMessageId: sourceId, sourceMemberId: "Codex",
          targetMemberId: "Claude Code", objective: "核验离线读写" }] },
    ];
    await goDelivery();
    const inherited = ownership.getByRole("region", { name: "版本移交" });
    await inherited.getByText("移交来源 · v0.6.0", { exact: true }).waitFor();
    const inheritedText = await inherited.innerText();
    for (const text of ["离线优先", "未提供", "测试断网重连", "Codex → Claude Code", "核验离线读写"]) {
      assert.ok(inheritedText.includes(text));
    }
    assert.doesNotMatch(inheritedText, /旧版决策|source-reply/);
    assert.ok(await inherited.evaluate(el => el.scrollWidth <= el.clientWidth));
    await versionButton("查看版本 v0.6.0").click();
    await inherited.getByText("旧版决策", { exact: true }).waitFor();
    assert.equal(await inherited.getByRole("button").count(), 0);
    assert.equal(await inherited.getByText("离线优先", { exact: true }).count(), 0);
    // B20a. Only a fresh scoped preview can authorize publishing a Git-bound version.
    const prepareRelease = () => {
      const version = versionBoard.versions[0];
      version.status = "awaiting_release";
      versionBoard.gitBindings[version.id] = { kind: "branch", value: "stable/v1", sha: commitSha };
      versionBoard.acceptance.push({ ...acceptanceRecord(version, "report-" + version.id, "approved"), decidedBy: "owner" });
    };
    const publishAt = publishCalls.length;
    const gitRelease = ownership.getByRole("region", { name: "Git 发布" });
    const releaseMode = gitRelease.getByLabel("发布方式", { exact: true });
    const reviewRelease = versionButton("预览发布");
    const commitRelease = versionButton("确认提交并发布");
    const panelRelease = versionButton("确认仅记录发布");
    prepareRelease();
    await versionButton("刷新进度").click();
    await versionButton("查看版本 v0.7.0").click();
    await acceptance.getByText("用户终验通过", { exact: true }).waitFor();
    assert.equal(await reviewRelease.count(), 0);
    versionBoard.canManage = true;
    await versionButton("刷新进度").click();
    await gitValue.waitFor();
    assert.equal(await release.count(), 0, "Git-bound versions cannot bypass preview through the old release button");
    assert.equal(await releaseMode.inputValue(), "commit");
    assert.equal(await commitRelease.count(), 0);
    await holdResponse("preview_git_release", "new-2");
    await reviewRelease.click();
    await waitForHeldResponse();
    await versionButton("查看版本 v0.6.0").click();
    await versionButton("查看版本 v0.7.0").click();
    await releaseResponse();
    assert.equal(await commitRelease.count(), 0, "A stale preview never returns after changing versions");
    await reviewRelease.click();
    await commitRelease.waitFor();
    const releaseText = await gitRelease.innerText();
    for (const text of [reopenedProject.group.workspacePath, "stable/v1", commitSha, "publish v0.7.0", "共享", "未暂存", "推送", ...stagedPaths]) {
      assert.ok(releaseText.includes(text), text);
    }
    assert.ok(await gitRelease.evaluate(el => el.scrollWidth <= el.clientWidth));
    if (!legacy) assert.ok(await commitRelease.evaluate(el => el.offsetWidth >= 44 && el.offsetHeight >= 44));
    await releaseMode.selectOption("panel");
    assert.equal(await commitRelease.count(), 0);
    assert.equal(await panelRelease.count(), 0);
    assert.equal((await gitRelease.innerText()).includes(stagedPaths[0]), false);
    await releaseMode.selectOption("commit");
    await reviewRelease.click();
    await commitRelease.click();
    await gitRelease.getByText(/暂存内容已变动/).waitFor();
    assert.equal(await commitRelease.count(), 0);
    assert.equal(await releaseMode.inputValue(), "commit");
    assert.ok(!(await gitRelease.innerText()).includes(publishedSha), "A failed commit has no published SHA");
    await releaseMode.selectOption("panel");
    await reviewRelease.click();
    await panelRelease.waitFor();
    assert.equal(await commitRelease.count(), 0);
    assert.equal(publishCalls.length, publishAt + 5);
    await holdResponse("confirm_git_release", "new-2");
    await panelRelease.click();
    await waitForHeldResponse();
    assert.ok(await panelRelease.evaluateAll(elements => elements.every(button => button.disabled)));
    await releaseResponse();
    await ownership.getByText("暂无活动版本", { exact: true }).waitFor();
    await versionButton("查看版本 v0.7.0").click();
    await gitRelease.getByText(/仅面板记录/).waitFor();
    assert.equal(await releaseMode.count(), 0);

    nextVersion("new-3", "v0.8.0");
    prepareRelease();
    await versionButton("刷新进度").click();
    await versionButton("查看版本 v0.8.0").click();
    assert.equal(await releaseMode.inputValue(), "commit");
    await reviewRelease.click();
    await commitRelease.click();
    const verifyCommit = versionButton("核对提交");
    await verifyCommit.waitFor();
    assert.equal(await versionButton("解除关联").count(), 0);
    assert.equal(await reviewRelease.count(), 0);
    assert.ok(!(await gitRelease.innerText()).includes(publishedSha));
    await verifyCommit.click();
    await ownership.getByText("暂无活动版本", { exact: true }).waitFor();
    await versionButton("查看版本 v0.8.0").click();
    await gitRelease.getByText(publishedSha, { exact: true }).waitFor();
    assert.ok(await gitRelease.evaluate(el => el.scrollWidth <= el.clientWidth));
    assert.equal(await reviewRelease.count(), 0);
    nextVersion("new-4", "v0.9.0");
    prepareRelease();
    await versionButton("刷新进度").click();
    await versionButton("查看版本 v0.9.0").click();
    emptyStage = true;
    await reviewRelease.click();
    await gitRelease.getByRole("alert").filter({ hasText: "暂存区没有可提交的变更" }).waitFor();
    assert.equal(await commitRelease.count(), 0);
    assert.equal(await panelRelease.count(), 0);
    assert.equal(await releaseMode.inputValue(), "commit");
    emptyStage = false;
    await reviewRelease.click();
    await commitRelease.click();
    await ownership.getByText("暂无活动版本", { exact: true }).waitFor();
    await gitRelease.getByText(publishedSha, { exact: true }).waitFor();
    assert.equal(await verifyCommit.count(), 0);
    assert.deepEqual(publishCalls.slice(publishAt).map(call => call.args.mode ?? call.name), [
      "commit", "commit", "commit", "confirm_git_release", "panel", "confirm_git_release",
      "commit", "confirm_git_release", "recover_git_release", "commit", "commit", "confirm_git_release",
    ]);
    // B21a. A snapshot is an explicit scope, with its own immutable local reference.
    const snapshotAt = publishCalls.length;
    nextVersion("new-5", "v0.10.0");
    prepareRelease();
    await versionButton("刷新进度").click();
    await versionButton("查看版本 v0.10.0").click();
    const makeSnapshot = versionButton("确认快照并发布");
    assert.equal(await releaseMode.inputValue(), "commit");
    assert.ok((await releaseMode.locator("option").allTextContents()).includes("整个工作区快照"));
    await releaseMode.selectOption("workspace");
    assert.equal(await makeSnapshot.count(), 0);
    assert.equal(publishCalls.length, snapshotAt);
    const exclusions = [".ohmyworkpanel/", ".gitignore", ".git/info/exclude", "全局", "敏感文件"];
    const beforeSnapshot = await gitRelease.innerText();
    for (const text of exclusions) assert.ok(beforeSnapshot.includes(text), text);
    await holdResponse("preview_git_release", "new-5");
    await reviewRelease.click();
    await waitForHeldResponse();
    if (!legacy) await page.setViewportSize({ width: 1800, height: 980 });
    await goChat();
    await groupButton(destination.group.name).click();
    await inDestination.waitFor();
    await releaseResponse();
    assert.equal(await page.getByText(snapshotRef, { exact: true }).count(), 0);
    await groupButton(reopenedProject.group.name).click();
    await bubbles.filter({ hasText: "为下一版补全检查" }).waitFor();
    if (!legacy) await page.setViewportSize({ width: 390, height: 740 });
    await goDelivery();
    assert.equal(await releaseMode.inputValue(), "commit");
    assert.equal(await makeSnapshot.count(), 0);
    await releaseMode.selectOption("workspace");
    badSnapshot = true;
    await reviewRelease.click();
    await gitRelease.getByRole("alert").filter({ hasText: "发布预览" }).waitFor();
    assert.equal(await makeSnapshot.count(), 0);
    badSnapshot = false;
    await reviewRelease.click();
    await makeSnapshot.waitFor();
    const workspaceText = await gitRelease.innerText();
    for (const text of [snapshotRef, "stable/v1", commitSha, "其他群", "未暂存", "未忽略", "磁盘",
      ...exclusions, "不推进当前分支", "不改动暂存区", "不推送", ...snapshotPaths]) {
      assert.ok(workspaceText.includes(text), text);
    }
    assert.doesNotMatch(workspaceText, /全部暂存文件|仅在面板记录发布/);
    assert.ok(workspaceText.indexOf("敏感文件") > workspaceText.indexOf(snapshotPaths.at(-1)),
      "Keep the sensitive-file warning near confirmation after long lists");
    assert.ok(await gitRelease.evaluate(el => el.scrollWidth <= el.clientWidth));
    if (!legacy) assert.ok(await makeSnapshot.evaluate(el => el.offsetWidth >= 44 && el.offsetHeight >= 44));
    await releaseMode.selectOption("commit");
    assert.equal(await makeSnapshot.count() + await commitRelease.count(), 0);
    assert.ok(!(await gitRelease.innerText()).includes(snapshotRef));
    await releaseMode.selectOption("workspace");
    await reviewRelease.click();
    await makeSnapshot.click();
    await gitRelease.getByText(/工作区内容已变化/).waitFor();
    assert.equal(await makeSnapshot.count(), 0);
    assert.ok(!(await gitRelease.innerText()).includes(snapshotSha));
    await releaseMode.selectOption("workspace");
    await reviewRelease.click();
    await holdResponse("confirm_git_release", "new-5");
    await makeSnapshot.click();
    await waitForHeldResponse();
    assert.equal(await makeSnapshot.count(), 0);
    await releaseResponse();
    await ownership.getByText("暂无活动版本", { exact: true }).waitFor();
    await gitRelease.getByText("已发布 · 整个工作区快照", { exact: true }).waitFor();
    await gitRelease.getByText(snapshotSha, { exact: true }).waitFor();
    await gitRelease.getByText(snapshotRef, { exact: true }).waitFor();
    assert.equal(await reviewRelease.count() + await makeSnapshot.count(), 0);
    assert.ok(await gitRelease.evaluate(el => el.scrollWidth <= el.clientWidth));
    await versionButton("查看版本 v0.9.0").click();
    await gitRelease.getByText(publishedSha, { exact: true }).waitFor();
    assert.equal(await gitRelease.getByText(snapshotRef, { exact: true }).count(), 0);
    assert.deepEqual(publishCalls.slice(snapshotAt).map(c => c.args.mode ?? c.name), [
      "workspace", "workspace", "workspace", "workspace", "confirm_git_release", "workspace", "confirm_git_release",
    ]);
    await goChat();
    // B20b. Git activity remains discoverable when the ordinary task queue is empty.
    const gitStartAt = gitDecisions.length;
    const beforeGitQueue = queueActions.length;
    const op = (action, status, fields) => ({
      id: "op-" + action, runId: "run-" + action, agentMemberId: "Codex", createdAt: 1,
      action, status, reason: "", canRetry: false, ...fields,
    });
    const failedCommit = op("commit", "failed", { reason: "暂存基线已更新", canRetry: true });
    const log = op("log", "queued");
    gitOps = { canManage: false, items: [
      failedCommit, log, op("status", "completed"), op("diff", "completed", { result: "private-diff-bytes" }),
    ] };
    reopenedProject.queue = { pending: [], waiting: [] };
    const signalGit = async revision => {
      reopenedProject.queue.gitActivity = revision;
      await page.evaluate(id => window.emitChat({ groupId: id, kind: "refresh" }), groupId);
    };
    await signalGit("one");
    await bar.getByText(/Git 操作待处理/).waitFor();
    const gitReads = () => calls.filter(name => name === "list_agent_git_actions").length;
    const beforeSameSignal = gitReads();
    await holdNextGroupState(groupId);
    await signalGit("one");
    await waitForHeldResponse();
    await releaseResponse();
    assert.equal(gitReads(), beforeSameSignal, "Refreshing an unchanged group cannot amplify Git list requests");
    await manage.click();
    const gitList = queue.getByRole("region", { name: "Agent Git 操作" });
    const gitRetry = gitList.getByRole("button", { name: "重试操作", exact: true });
    const gitSkip = gitList.getByRole("button", { name: "跳过操作", exact: true });
    await gitList.getByText("暂存基线已更新", { exact: true }).waitFor();
    const showGitHistory = gitList.locator("summary").filter({ hasText: "操作历史" });
    await showGitHistory.click();
    await row("查看差异").filter({ hasText: "已完成" }).waitFor();
    assert.doesNotMatch(await gitList.innerText(), /private-diff-bytes|run-commit|op-commit/);
    assert.equal(await gitRetry.count(), 0);
    assert.equal(await gitSkip.count(), 0);
    gitOps.canManage = true;
    await holdResponse("list_agent_git_actions", groupId);
    await signalGit("two");
    await waitForHeldResponse();
    gitOps.canManage = false;
    failedCommit.reason = "最新状态仅查看";
    await signalGit("three");
    await gitList.getByText("最新状态仅查看", { exact: true }).waitFor();
    await releaseResponse();
    assert.equal(await gitRetry.count(), 0, "Stale management rights must not replace the fresh read-only response");
    gitOps.canManage = true;
    await signalGit("four");
    await gitRetry.waitFor();
    if (!legacy) {
      assert.ok(await gitList.evaluate(el => el.scrollWidth <= el.clientWidth));
      assert.ok(await gitRetry.evaluate(el => el.offsetHeight >= 44 && el.offsetWidth >= 44));
    }
    gitOps.canManage = false;
    await gitRetry.click();
    await queue.getByRole("alert").filter({ hasText: "管理权限已撤回" }).waitFor();
    assert.equal(await gitRetry.count(), 0, "Do not leave stale retry controls after a rejected decision");
    gitOps.canManage = true;
    await signalGit("five");
    await holdResponse("decide_agent_git_action", groupId);
    await gitRetry.click();
    await waitForHeldResponse();
    assert.ok(await gitRetry.evaluateAll(elements => elements.every(button => button.disabled)));
    await releaseResponse();
    await row("提交暂存内容").filter({ hasText: "等待执行" }).waitFor();
    log.status = "completed";
    failedCommit.status = "running";
    await signalGit("six");
    await row("提交暂存内容").filter({ hasText: "执行中" }).waitFor();
    failedCommit.status = "completed";
    gitOps.items.unshift(op("branch", "failed", { reason: "分支结果待核对" }));
    reopenedProject.queue.waiting = [queueItem("normal-wait", "仍在排队")];
    await signalGit("seven");
    await row("创建本地分支").filter({ hasText: "分支结果待核对" }).waitFor();
    await row("仍在排队").waitFor();
    assert.equal(await gitRetry.count(), 0, "Never expose retry for uncertain writes");
    await gitSkip.click();
    await showGitHistory.filter({ hasText: "5" }).click();
    await row("创建本地分支").filter({ hasText: "已跳过" }).waitFor();
    assert.deepEqual(gitDecisions.slice(gitStartAt), [
      { groupId, id: "op-commit", decision: "retry" }, { groupId, id: "op-commit", decision: "retry" },
      { groupId, id: "op-branch", decision: "skip" },
    ]);
    assert.equal(queueActions.length, beforeGitQueue);
    await queue.getByRole("button", { name: "关闭弹窗" }).click();
    await queue.waitFor({ state: "hidden" });
    // B20c. Remote writes and local fast-forwards have distinct one-use approval tickets.
    const approvalsStart = gitDecisions.length;
    const target = "review/" + "release-".repeat(11) + "heads";
    const preview = {
      workspacePath: "/work/shared/project", sourceBranch: "feature/check", sourceSha: commitSha,
      targetBranch: target, targetSha: null, destination: "https://git.example.invalid/team/" + "project".repeat(8) + ".git",
    };
    const push = op("push", "awaitingApproval", { approval: preview });
    gitOps = { canManage: false, items: [push] };
    reopenedProject.queue.waiting = [];
    await signalGit("push-read-only");
    await bar.getByText(/Git 操作待审批/).waitFor();
    await manage.click();
    const gitChoice = name => gitList.getByRole("button", { name, exact: true });
    const pushYes = gitChoice("批准本次推送");
    const mergeYes = gitChoice("批准本次合并");
    const refuse = gitChoice("拒绝本次操作");
    await row("推送").filter({ hasText: "待审批" }).waitFor();
    assert.doesNotMatch(await gitList.innerText(), /git\.example|work\/shared|run-push|feature\/check/);
    assert.equal(await pushYes.count() + await refuse.count(), 0);
    gitOps.canManage = true;
    await signalGit("push-ready");
    await pushYes.waitFor();
    const pushCard = await gitList.innerText();
    for (const text of ["Codex", "run-push", reopenedProject.group.name, "单次审批", "任务审阅",
      preview.workspacePath, preview.sourceBranch, commitSha, target, preview.destination, "未连接远端", "未知"]) {
      assert.ok(pushCard.includes(text), text);
    }
    assert.equal(await gitList.getByRole("link").count(), 0);
    assert.equal(await gitRetry.count() + await gitSkip.count() + await mergeYes.count(), 0);
    assert.equal(gitDecisions.length, approvalsStart);
    assert.ok(await gitList.evaluate(el => el.scrollWidth <= el.clientWidth));
    if (!legacy) {
      for (const choice of [pushYes, refuse]) {
        assert.ok(await choice.evaluate(el => el.offsetHeight >= 44 && el.offsetWidth >= 44));
      }
    }
    await refuse.click();
    await gitList.getByRole("status").filter({ hasText: "请求已拒绝，本次不会执行" }).waitFor();
    await showGitHistory.filter({ hasText: "1" }).click();
    await row("推送").filter({ hasText: "已拒绝" }).waitFor();
    assert.equal(await gitRetry.count() + await pushYes.count(), 0);
    const mergePreview = { ...preview, targetBranch: "main", targetSha: "c".repeat(64), destination: null };
    const merge = op("merge", "awaitingApproval", { approval: mergePreview });
    gitOps.items = [merge];
    await signalGit("merge");
    await mergeYes.waitFor();
    assert.ok((await gitList.innerText()).includes(mergePreview.targetSha));
    assert.match(await gitList.innerText(), /快进/);
    assert.doesNotMatch(await gitList.innerText(), /git\.example/);
    await holdResponse("decide_agent_git_action", groupId);
    await mergeYes.click();
    await waitForHeldResponse();
    assert.equal(await mergeYes.count(), 0, "One approval per preview");
    await releaseResponse();
    await row("合并").filter({ hasText: "等待执行" }).waitFor();
    Object.assign(merge, { status: "failed", canRetry: true, reason: "目标分支发生变化" });
    await signalGit("merge-failed");
    await gitRetry.waitFor();
    assert.match(await gitList.innerText(), /重试后需要重新审批/);
    await gitRetry.click();
    await row("合并").filter({ hasText: "等待执行" }).waitFor();
    Object.assign(merge, { status: "awaitingApproval", id: "merge-new", canRetry: false, approval: mergePreview });
    await signalGit("merge-preview");
    await mergeYes.click();
    await row("合并").filter({ hasText: "等待执行" }).waitFor();
    const again = op("push", "awaitingApproval", { id: "old-ticket", approval: preview });
    gitOps.items = [again];
    await holdResponse("list_agent_git_actions", groupId);
    await signalGit("push-old");
    await waitForHeldResponse();
    Object.assign(again, { id: "new-ticket", approval: { ...preview, targetBranch: "after-restart" },
      reason: "重启后原批准已失效，请重新核对并批准。" });
    await signalGit("push-new");
    await gitList.getByText("after-restart", { exact: true }).waitFor();
    await releaseResponse();
    assert.match(await gitList.innerText(), /重启后原批准已失效/);
    assert.ok(!(await gitList.innerText()).includes(target));
    await pushYes.click();
    await row("推送").filter({ hasText: "等待执行" }).waitFor();
    Object.assign(again, { status: "failed", reason: "推送结果未知，请核对远端分支。" });
    await signalGit("push-unknown");
    await gitSkip.waitFor();
    assert.equal(await gitRetry.count() + await pushYes.count(), 0);
    assert.deepEqual(gitDecisions.slice(approvalsStart), [
      { groupId, id: "op-push", decision: "reject" },
      { groupId, id: "op-merge", decision: "approve" },
      { groupId, id: "op-merge", decision: "retry" },
      { groupId, id: "merge-new", decision: "approve" },
      { groupId, id: "new-ticket", decision: "approve" },
    ]);
    assert.equal(queueActions.length, beforeGitQueue);
    await queue.getByRole("button", { name: "关闭弹窗" }).click();
    await queue.waitFor({ state: "hidden" });
    gitOps = undefined;
    delete reopenedProject.queue;
    versionBoard = undefined;
    delete reopenedProject.versionBindings;
    reopenedProject.runs = [];
    // B21b/B22. Cards come from the current group's projection, never the text or group name.
    const previousSource = reopenedProject.messages;
    const previousTarget = destination.messages;
    const question = "下个版本先做什么？";
    const disclosed = "改进离线体验 " + "验收".repeat(52) + " <img>摘要";
    const hidden = "private-denial-reason";
    const collabMessage = (id, group, senderMemberId, content) => ({
      id, groupId: group.id, senderMemberId, content, createdAt: 1, status: "completed",
    });
    const copied = '!collab {"group":"同名群","scope":"roadmap","question":"示例"}';
    reopenedProject.messages = [
      collabMessage("local-shared", reopenedProject.group, "Codex", "源群请求事项"),
      collabMessage("example", reopenedProject.group, "owner", copied),
    ];
    const outgoing = { id: "opaque-request", messageId: "local-shared", direction: "outgoing", peerName: "同名群",
      scope: "roadmap", question, status: "pending", summary: hidden, waitMode: "hold", priority: "high", attempt: 1 };
    reopenedProject.queue = { pending: [], waiting: [] };
    reopenedProject.collaborations = [outgoing, { ...outgoing, id: "not-here", messageId: "other-group", status: "accepted" }];
    await page.reload();
    await bubbles.filter({ hasText: "源群请求事项" }).waitFor();
    const guideEntry = button("跨群协作");
    assert.equal(await guideEntry.count(), 1, "Both composers must offer a way to discover cross-group requests");
    const crossCards = page.getByRole("group", { name: "跨群协作卡片", exact: true });
    await crossCards.filter({ hasText: "等待授权" }).waitFor();
    assert.equal(await crossCards.count(), 1);
    assert.match(await crossCards.innerText(), /发往\s*同名群/);
    assert.match(await crossCards.innerText(), /路线图/);
    assert.ok((await crossCards.innerText()).includes(question));
    assert.match(await crossCards.innerText(), /保留执行位/, "BR-171: source shows why normal work is waiting");
    assert.match(await crossCards.innerText(), /高优先级/);
    assert.match(await crossCards.innerText(), /第 1 次请求/);
    assert.match(await crossCards.innerText(), /第 1 层/, "BR-175: older requests without a depth are one hop");
    assert.match(await bar.innerText(), /跨群协作等待中/);
    assert.doesNotMatch(await crossCards.innerText(), /private-denial-reason|opaque-request|授权摘要/);
    assert.ok(await bubbles.filter({ hasText: "!collab" }).isVisible());
    const beforeGuide = projectRequests.length;
    await composer.fill("尚未发送的内容");
    await guideEntry.click();
    const guideDialog = page.getByRole("dialog", { name: "跨群协作指南" });
    await guideDialog.getByText(/完整群名/).waitFor();
    const guideText = await guideDialog.innerText();
    for (const text of ["完整群名", "会话", "经验", "记忆", "路线图", "版本", "任务", "Agent", "摘要", "每个参与群", "最多三层", "不能绕回"]) {
      assert.ok(guideText.includes(text), text);
    }
    if (!legacy) {
      assert.ok(await guideDialog.evaluate(el => el.scrollWidth <= el.clientWidth));
      const touchable = el => el.offsetWidth >= 44 && el.offsetHeight >= 44;
      assert.ok(await guideEntry.evaluate(touchable));
      assert.ok(await guideDialog.getByRole("button", { name: "关闭弹窗" }).evaluate(touchable));
    }
    await guideDialog.getByRole("button", { name: "关闭弹窗" }).click();
    assert.equal(await composer.inputValue(), "尚未发送的内容");
    assert.equal(projectRequests.length, beforeGuide);
    await composer.fill("");
    // BR-171–174. One request, one local card. Old messages may have been paged out.
    const collabStart = queueActions.length;
    const refreshCollab = () => page.evaluate(id => window.emitChat({ groupId: id, kind: "refresh" }), groupId);
    const localDecisions = { runId: "ordinary-task", requesterMemberId: "owner" };
    Object.assign(outgoing, { status: "retrying", nextRetryAt: 1924992020000 });
    await refreshCollab();
    await crossCards.getByText("等待重试", { exact: true }).waitFor();
    assert.match(await crossCards.innerText(), /下次请求/);
    assert.doesNotMatch(await crossCards.innerText(), /private-denial-reason|授权摘要/);
    assert.equal(await button("再请求一次").count(), 0);
    delete outgoing.nextRetryAt;
    const manual = decisionId => Object.assign(outgoing, { status: "manual", ...localDecisions, decisionId });
    outgoing.attempt = 2;
    manual("decision-2");
    await refreshCollab();
    await crossCards.getByText("待人工处理", { exact: true }).waitFor();
    assert.match(await crossCards.innerText(), /管理队列/);
    assert.doesNotMatch(await crossCards.innerText(), /private-denial-reason|保留执行位|decision-2/);
    const sourceMessages = reopenedProject.messages;
    reopenedProject.messages = sourceMessages.slice(1);
    await page.reload();
    await bar.getByText(/跨群协作待处理/).waitFor();
    assert.equal(await crossCards.count(), 0);
    await manage.click();
    const decisions = queue.getByRole("region", { name: "跨群协作待处理" });
    const askAgain = decisions.getByRole("button", { name: "再请求一次" });
    await askAgain.waitFor();
    assert.ok((await decisions.innerText()).includes(question));
    assert.doesNotMatch(await decisions.innerText(), /private-denial-reason|授权摘要|decision-2|ordinary-task|opaque-request/);
    if (!legacy) {
      assert.ok(await queue.evaluate(el => el.scrollWidth <= el.clientWidth));
      assert.ok(await askAgain.evaluate(el => el.offsetWidth >= 44 && el.offsetHeight >= 44));
    }
    await holdResponse("queue_action", "decision-2");
    await askAgain.click();
    await waitForHeldResponse();
    assert.ok(await askAgain.isDisabled());
    assert.ok(await decisions.getByRole("button", { name: "结束协作" }).isDisabled());
    await askAgain.evaluate(el => el.click());
    await releaseResponse();
    await decisions.waitFor({ state: "hidden" });
    assert.deepEqual(queueActions.slice(collabStart), [
      { groupId, action: "collab_retry", runId: "ordinary-task", decisionId: "decision-2" },
    ]);
    reopenedProject.messages = sourceMessages;
    await page.reload();
    await crossCards.getByText("第 3 次请求", { exact: true }).waitFor();
    assert.equal(await crossCards.count(), 1);
    manual("decision-3");
    await refreshCollab();
    await bar.getByText(/跨群协作待处理/).waitFor();
    await manage.click();
    await decisions.getByRole("button", { name: "结束协作", exact: true }).click();
    await crossCards.getByText("已结束", { exact: true }).waitFor();
    assert.deepEqual(queueActions.at(-1), { groupId, action: "collab_end", runId: "ordinary-task", decisionId: "decision-3" });
    assert.equal(queueActions.length, collabStart + 2);
    assert.equal(await manage.count(), 0);
    assert.doesNotMatch(await crossCards.innerText(), /private-denial-reason|保留执行位|授权摘要/);

    // BR-175. A parent retains its execution slot while the next group asks for its own authorization.
    Object.assign(outgoing, {
      id: "other-request", depth: 1, attempt: 1, status: "forwarded", via: ["不得展示的中间站"],
      summary: "下游原文不得外传", reason: "下游拒绝理由",
    });
    await refreshCollab();
    await crossCards.filter({ hasText: "转询中" }).waitFor();
    assert.match(await crossCards.innerText(), /保留执行位/);
    assert.match(await bar.innerText(), /跨群协作等待中/);
    await manage.click();
    const forwarded = queue.getByRole("region", { name: "跨群协作等待中" });
    await forwarded.getByText("转询中", { exact: true }).waitFor();
    assert.match(await forwarded.innerText(), /第 1 层/);
    assert.doesNotMatch(await page.locator("body").innerText(), /不得展示|下游原文|拒绝理由|再请求一次|结束协作/);
    await queue.getByRole("button", { name: "关闭弹窗" }).click();
    Object.assign(outgoing, { waitMode: "yield", status: "accepted", summary: disclosed });
    await page.evaluate(id => window.emitChat({ groupId: id, kind: "refresh" }), groupId);
    await crossCards.getByText(disclosed, { exact: true }).waitFor();
    assert.match(await crossCards.innerText(), /已授权/);
    assert.equal(await crossCards.locator("a,img,em,script").count(), 0);
    assert.ok(await crossCards.evaluate(el => el.scrollWidth <= el.clientWidth));

    assert.match(await crossCards.innerText(), /让位/);

    // Isolated tasks support legitimate controls only, even for a platform admin.
    reopenedProject.isolatedCollaborationRunIds = ["isolated-wait", "isolated-run"];
    reopenedProject.queue = {
      pending: [],
      running: { runId: "isolated-run", requesterMemberId: "owner", agentMemberId: "Codex",
        warningId: "silent", appended: ["private-running"] },
      waiting: [
        { ...queueItem("isolated-wait", "private-queue"), collaborationPriority: "high" },
        queueItem("normal-wait", "普通排队"),
      ],
    };
    await refreshCollab();
    await bar.getByRole("alert").filter({ hasText: "5 分钟" }).waitFor();
    await manage.click();
    await active.waitFor();
    assert.doesNotMatch(await queue.innerText(), /private-queue|private-running|暂停任务|追加指令/);
    const isolatedWait = waiting.first();
    assert.match(await isolatedWait.innerText(), /高优先级/);
    assert.doesNotMatch(await isolatedWait.innerText(), /修改指令|重试|更换 Agent/);
    assert.ok(await isolatedWait.getByRole("button", { name: "插队" }).isEnabled());
    assert.ok(await isolatedWait.getByRole("button", { name: "取消任务" }).isEnabled());
    assert.ok(await isolatedWait.getByRole("button", { name: "下移" }).isDisabled());
    assert.ok(await active.getByRole("button", { name: "立即停止" }).isEnabled());
    await active.getByRole("button", { name: "继续等待" }).click();
    await active.getByRole("alert").waitFor({ state: "hidden" });
    assert.deepEqual(queueActions.at(-1), { groupId, action: "continue_waiting", runId: "isolated-run", warningId: "silent" });
    await queue.getByRole("button", { name: "关闭弹窗" }).click();
    delete reopenedProject.isolatedCollaborationRunIds;
    delete reopenedProject.queue;

    // The receiving group owns its own message IDs. Even reusing a local id in this fixture must not join results.
    destination.messages = [
      collabMessage("local-target", destination.group, "owner", "目标群收到请求"),
      collabMessage("local-shared", destination.group, "owner", "另一条申请"),
    ];
    destination.collaborations = [
      { ...outgoing, messageId: "local-target", direction: "incoming" },
      { ...outgoing, id: "another", direction: "incoming", scope: "memory", question: "记忆请求",
        status: "rejected", summary: hidden },
    ];
    if (!legacy) await page.setViewportSize({ width: 1800, height: 980 });
    await groupButton(destination.group.name).click();
    await bubbles.filter({ hasText: "目标群收到请求" }).waitFor();
    if (!legacy) await page.setViewportSize({ width: 390, height: 740 });
    const received = crossCards.filter({ hasText: "授权摘要" });
    await received.waitFor();
    assert.match(await received.innerText(), /来自\s*同名群/);
    assert.ok((await received.innerText()).includes(disclosed));
    const denied = crossCards.filter({ hasText: "已拒绝" });
    assert.equal(await crossCards.count(), 2);
    assert.match(await denied.innerText(), /记忆请求/);
    assert.doesNotMatch(await denied.innerText(), /private-denial-reason|改进离线体验|授权摘要/);
    assert.ok(await received.evaluate(el => el.scrollWidth <= el.clientWidth));
    Object.assign(destination.collaborations[0], { status: "manual", ...localDecisions, decisionId: "must-never-act" });
    destination.queue = { pending: [], waiting: [] };
    await page.evaluate(id => window.emitChat({ groupId: id, kind: "refresh" }), destination.group.id);
    await crossCards.filter({ hasText: "待人工处理" }).waitFor();
    assert.equal(await manage.count(), 0, "Only the requesting group can retry or end a request");
    assert.doesNotMatch(await page.locator("body").innerText(), /must-never-act|再请求一次|结束协作|改进离线体验/);
    delete destination.queue;
    destination.collaborations[0].status = "unavailable";
    await page.evaluate(id => window.emitChat({ groupId: id, kind: "refresh" }), destination.group.id);
    await crossCards.filter({ hasText: "不可用" }).waitFor();
    assert.equal(await received.count(), 0);
    assert.doesNotMatch(await page.locator("body").innerText(), /private-denial-reason|改进离线体验|opaque-request/);
    // A middle group may have independent incoming and outgoing cards for the same question.
    destination.messages = [
      collabMessage("middle-in", destination.group, "owner", "请求方"),
      collabMessage("middle-out", destination.group, "Codex", "转询方"),
      collabMessage("fourth", destination.group, "Codex", "异常关联"),
    ];
    const parentHop = { ...outgoing, id: "parent", messageId: "middle-in", direction: "incoming",
      peerName: "设计组", depth: 2, status: "forwarded", summary: "不允许透传" };
    const childHop = { ...outgoing, id: "child", messageId: "middle-out", peerName: "计划组", depth: 3,
      summary: "仅给相邻群的授权" };
    destination.collaborations = [parentHop, childHop, {
      ...childHop, id: "invalid", messageId: "fourth", peerName: "第四层", depth: 4, summary: "禁止展示第四层",
    }];
    const refreshMiddle = () => page.evaluate(id => window.emitChat({ groupId: id, kind: "refresh" }), destination.group.id);
    await refreshMiddle();
    const localParent = crossCards.filter({ hasText: "第 2 层" });
    const localChild = crossCards.filter({ hasText: "第 3 层" });
    await localParent.getByText("转询中", { exact: true }).waitFor();
    assert.match(await localParent.innerText(), /来自\s*设计组/);
    assert.doesNotMatch(await localParent.innerText(), /计划组|相邻群的授权|授权摘要/);
    assert.match(await localChild.innerText(), /发往\s*计划组/);
    assert.match(await localChild.innerText(), /仅给相邻群的授权/);
    assert.equal(await crossCards.count(), 2);
    assert.doesNotMatch(await page.locator("body").innerText(), /第四层|不允许透传|下游原文|不得展示|拒绝理由/);
    assert.ok(await localChild.evaluate(el => el.scrollWidth <= el.clientWidth));
    Object.assign(parentHop, { status: "accepted", summary: "本层另行批准的内容" });
    await refreshMiddle();
    await localParent.getByText("本层另行批准的内容", { exact: true }).waitFor();
    assert.doesNotMatch(await localParent.innerText(), /仅给相邻群的授权/);
    assert.doesNotMatch(await localChild.innerText(), /本层另行批准的内容/);
    reopenedProject.messages = previousSource;
    destination.messages = previousTarget;
    delete reopenedProject.collaborations;
    delete destination.collaborations;
  }
  // BR-257. The narrow view writes only to the selected group. Re-open
  // through the legacy settings pane to check that the name came from IPC.
  const profile = page.getByRole("region", { name: "群资料", exact: true });
  const editProfile = profile.getByRole("button", { name: "编辑群资料", exact: true });
  const groupName = profile.getByLabel("群名称", { exact: true });
  const otherName = destination.group.name;
  await page.setViewportSize({ width: 390, height: 740 });
  await page.goto("http://desktop.test/");
  await page.getByTitle("群设置", { exact: true }).click();
  await editProfile.click();
  await groupName.fill("更名后的团队");
  await profile.getByRole("button", { name: "保存群资料", exact: true }).click();
  await profile.getByText("群资料已保存。", { exact: true }).waitFor();
  assert.equal(calls.filter(c => c === "update_group_profile_cmd").length, 1);
  assert.equal(destination.group.name, otherName);
  await page.setViewportSize({ width: 1800, height: 980 });
  await page.goto("http://desktop.test/?design=legacy");
  await page.getByRole("tab", { name: "设置", exact: true }).click();
  await editProfile.click();
  assert.equal(await groupName.inputValue(), "更名后的团队");
  await groupName.fill("不保存");
  await profile.getByRole("button", { name: "取消", exact: true }).click();
  assert.equal(calls.filter(c => c === "update_group_profile_cmd").length, 1);

  // BR-264. An active goal alone needs explicit confirmation. On restore
  // the earlier confirmation must not be sent again.
  const archive = page.locator('[data-archive-id="group-2"]');
  await archive.click();
  const archiveDialog = page.getByRole("dialog", { name: "归档群组", exact: true });
  await archiveDialog.getByRole("button", { name: "确认归档" }).waitFor();
  assert.deepEqual(await archiveDialog.locator("dd").allTextContents(), ["0", "0", "0", "1"]);
  await archiveDialog.getByRole("button", { name: "取消" }).click();
  assert.ok(!calls.includes("apply_group_archive_cmd"));
  await archive.click();
  await archiveDialog.getByRole("button", { name: "确认归档" }).click();
  await page.getByText("本群已归档，仅可查看历史。", { exact: true }).first().waitFor();
  assert.equal(await page.locator(".wp-composer textarea").count(), 0);
  await page.getByRole("tab", { name: "设置", exact: true }).click();
  const archivedRules = page.getByRole("region", { name: "群规则", exact: true });
  await archivedRules.getByText("群已归档，恢复后可修改。", { exact: true }).waitFor();
  assert.ok(await archivedRules.getByLabel("群公告", { exact: true }).isDisabled());
  assert.equal(await editProfile.count(), 0);
  await archive.click();
  await page.getByRole("dialog", { name: "恢复群组", exact: true }).getByRole("button", { name: "确认恢复" }).click();
  await page.locator(".wp-composer textarea").waitFor();
  assert.equal(calls.filter(c => c === "apply_group_archive_cmd").length, 2);
  assert.ok(!calls.includes("set_group_archived_cmd"));

  // A deletion uses an independent preview even without active work.
  await page.getByRole("tab", { name: "设置", exact: true }).click();
  const deleteButton = button("永久删除项目群");
  const deletePane = page.getByRole("region", { name: "永久删除项目群", exact: true });
  const deleteName = deletePane.getByRole("textbox", { name: "输入群名称" });
  await deleteButton.click();
  await deleteName.fill("另一个群");
  assert.ok(await button("确认永久删除").isDisabled());
  await deletePane.getByRole("button", { name: "取消", exact: true }).click();
  assert.ok(!calls.includes("delete_project_group_cmd"));
  await deleteButton.click();
  await deleteName.fill("更名后的团队");
  await button("确认永久删除").click();
  await page.locator('[data-group-id="group-3"]').first().waitFor();
  assert.equal(calls.filter(n => n === "delete_project_group_cmd").length, 1);
  assert.equal(calls.filter(n => n === "preview_group_deletion_cmd").length, 2);

  // Chat-only groups keep their announcement without project-only controls.
  reopenedProject = createdStates.get("group-3");
  groupRules = { groupId: reopenedProject.group.id, canEdit: true, announcement: "", reviewRules: [], conflictKeywords: [] };
  await page.goto("http://desktop.test/");
  await button("群公告").click();
  const chatRules = page.getByRole("region", { name: "群规则", exact: true });
  await chatRules.getByLabel("群公告", { exact: true }).fill("聊天群约定");
  assert.equal(await chatRules.getByLabel("冲突关键词").count(), 0);
  assert.equal(await button("添加审查规则").count(), 0);
  await button("保存公告").click();
  await chatRules.getByText("已保存群公告。", { exact: true }).waitFor();
  assert.deepEqual(ruleSaves.at(-1), {
    groupId: reopenedProject.group.id, announcement: "聊天群约定", reviewRules: [], conflictKeywords: [],
  });
  reopenedProject = undefined;

  // Legacy installations return no guideAccess and must bypass the new empty state.
  state = { step: "ready", username: null };
  await page.goto("http://desktop.test/");
  await page.locator(".pv-root").waitFor();
  assert.deepEqual(errors, []);
  console.log("Desktop startup OK: create admin, resume, detect, install retry, confirm/revoke, endpoint preview, cancel, save, skip, empty/chat/project, resume, mention, legacy, project directory, manual team, template, admin, chat, ordered mentions, reply and cancel, delayed group changes, handoffs, queue, pause, resume, append, live logs, silence decisions, lazy delivery evidence, project rule permissions, conflict decisions, rework, manual approval, queue priority, version selection, release lock, preserved drafts, Git previews, version suggestions, clarification, roadmap review, dynamic Waves, pause, resume, precheck, final acceptance and manual release, private waiting requests, inheritance, scoped Git release preview, recovery, panel-only publication, explicit workspace snapshots, Agent Git decisions and one-time push/merge approval cross-group cards, priority, retries, manual decisions and goal lifecycle, plans, delegation history, goal changes, platform log permissions, CLI session status, project knowledge private lookup summaries, group profiles and archive confirmation");
} finally {
  await browser.close();
}

// BR-324: the desk must send decisions itself, with the correct run after resume.
async function exerciseSceneControls({ page, legacy, desk, groupId, reopenedProject, projectRun, queueActions, stoppedRuns }) {
  const before = queueActions.length;
  const stops = stoppedRuns.length;
  reopenedProject.queue = { pending: [], waiting: [] };
  projectRun("scene-active");
  await page.reload();
  await page.locator(legacy ? ".group-nav" : "#tabs").getByRole("button", { name: /场景/ }).click();
  const actors = page.getByRole("group", { name: "成员执行状态" });
  await actors.getByRole("button", { name: /Codex.*工作/ }).click();
  const action = name => desk.getByRole("button", { name, exact: true });
  await desk.getByText("当前进度 scene-active", { exact: true }).waitFor();
  await action("暂停任务").click();
  await desk.getByText(/不支持原地挂起/).waitFor();
  assert.equal(queueActions.length, before);
  await action("确认中断").click();
  await action("恢复执行").click();
  await desk.getByText("当前进度 scene-resumed", { exact: true }).waitFor();
  await action("立即停止").click();
  await action("立即停止").waitFor({ state: "hidden" });
  await action("关闭弹窗").click();
  await page.reload();
  await page.locator(legacy ? ".group-nav" : "#tabs").getByRole("button", { name: /场景/ }).waitFor();
  assert.deepEqual(queueActions.slice(before), [
    { action: "pause", groupId, runId: "scene-active" },
    { action: "resume", groupId, runId: "scene-active" },
  ]);
  assert.deepEqual(stoppedRuns.slice(stops), ["scene-resumed"]);
  assert.equal(reopenedProject.queue.running, null);
}
