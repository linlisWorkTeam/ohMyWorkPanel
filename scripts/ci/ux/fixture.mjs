// The same local-only story drives real desktop assets, screenshots and interaction probes.
// No application database, subprocess, network model or real project transcript is involved.
import assert from "node:assert/strict";

export const now = Date.parse("2026-12-17T10:24:00+08:00");
export const project = "协作工作台 · 移动端体验优化";
export const path = "D:\\Projects\\workbench\\reports\\mobile\\checks\\layout-390.json";
export const digest = "87af1d92".repeat(8);
const gib = 1024 ** 3;

// Keep long replies representative, including prose, code, links, files and
// grouped findings. A short paragraph repeated dozens of times hides visual regressions.
function reviewHistory() {
  const checks = [
    ["群名和成员", "打开成员列表，返回聊天时核对群名与阅读位置。"],
    ["触控操作", "检查消息末尾的引用、复制和查看交付按钮。"],
    ["工作区路径", "核对路径换行处，复制后保留文件名和目录分隔符。"],
    ["正文阅读", "展开完整原文并切换页签，检查返回后的位置。"],
    ["回执与审阅", "分别检查未交付、执行失败和明确批准的状态。"],
  ];
  const matrix = [320, 390, 720, 1024].flatMap(width => checks.map(([title, action]) =>
    `${width} px · ${title}　${action}`));
  return [
    "**复核结论**",
    "- 窄屏成员入口可用，长路径换行后仍能复制。\n- [公开说明](https://example.org/guide)",
    "### 检查范围",
    "用同一个项目群分别验证手机和桌面布局。测试数据使用虚构的成员和文件，以下内容仅用于界面验收。",
    ...matrix.map((text, index) => (index + 1) + ". " + text),
    "### 需要保留的证据",
    "文件 " + String.fromCharCode(96) + path + String.fromCharCode(96) + "\nSHA-256 " + digest,
    "### 下一步",
    "请核对路径和校验值，再用真机复查键盘弹出时的可读区域。浏览器视口模拟没有覆盖系统输入法。",
    "原文结束。",
  ].join("\n\n");
}

function makeState(name, id, groupKind = "project", archived = false) {
  const group = {
    id, name, groupKind, archived, ownerMemberId: "owner", adminMemberId: "lead",
    workspacePath: groupKind === "project" ? "D:\\Projects\\workbench" : "",
    announcement: "先检查手机端的核心操作，再核对浅色和深色模式。提交结果时请附上复现步骤与截图。".repeat(6),
  };
  const members = [
    ["owner", "林晓", "owner", "user"],
    ["lead", "Astra", "协调需求、分配任务，确认交付范围与验收标准。", "agent", "codex"],
    ["dev", "OpenCode", "前端开发 · 跟进布局和交互问题。", "agent", "opencode"],
    ["qa", "Sol", "独立验收 · 核对手机端操作与截图。\n\n先按用户路径检查群名、成员列表和执行回执，再独立复测窄屏、横屏、深色主题和大字号。\n\n遇到问题时，记录复现步骤、预期结果和实际画面。只在证据齐全后给出验收结论。", "agent", "claude-code"],
    ["writer", "文档助手", "整理项目说明和发版记录", "chatbot", "chatbot-custom"],
    ["peer", "周远", "产品设计", "user"],
  ].map(([memberId, displayName, roleDescription, kind, adapter]) => ({
    id: memberId, displayName, roleDescription, kind, adapter, groupId: id, isActive: true,
    authUserId: memberId === "owner" ? "seed-user-root" : null,
    runtimeStatus: kind === "user" ? undefined : "ready",
  }));
  return { group, members, messages: [], runs: [] };
}

export function scenario(kind = "chat") {
  const main = makeState(project, "main");
  const states = [main, makeState("产品讨论", "talk", "chat"), makeState("发布准备", "release"),
    makeState("历史项目", "archive", "project", true)];
  states[2].group.unreadCount = 3;
  const calls = [];
  const message = (id, senderMemberId, content, minutes, status = "completed") =>
    ({ id, groupId: "main", senderMemberId, content, createdAt: now - minutes * 60000, status });
  const run = (id, agentMemberId, root, status, minutes, extra = {}) => ({
    id: "run-" + id, groupId: "main", agentMemberId, rootMessageId: root, outputMessageId: id, depth: 0,
    status, startedAt: now - (minutes + 1) * 60000, completedAt: now - minutes * 60000, ...extra,
  });
  const request = message("request", "owner", "@OpenCode 请调整手机端的成员入口，完成后交给 Sol 独立验收。", 12);
  const done = message("answer", "dev", "**已完成成员入口调整**\n\n- 将入口固定在群标题右侧，显示成员人数。\n- 抽屉支持键盘关闭，退出后回到原来的阅读位置。", 8);
  main.messages.push(request, done, message("review", "qa", "**验收通过** · 已核对 390 px 和 720 px 两种宽度。长群名不会遮挡成员按钮，输入框可正常使用。", 2));
  main.runs.push(run("answer", "dev", request.id, "completed", 8, { reviewStatus: "approved" }),
    run("review", "qa", request.id, "completed", 2));
  states[3].messages = [{ ...request, id: "archived", groupId: "archive", content: "已归档，保留这条历史记录。" }];
  if (kind === "history") {
    const stages = ["核对群名与标题", "打开成员列表", "核对长职责", "返回群聊", "验证路径复制",
      "切换主题", "复查键盘焦点", "确认历史位置", "检查执行详情", "保存截图"];
    main.messages.unshift(...Array.from({ length: 80 }, (_, i) => message("old" + i, "lead",
      `第 ${Math.floor(i / stages.length) + 1} 轮复核 · ${stages[i % stages.length]}`, 1500 - i)));
    main.messages.push(message("long", "qa", reviewHistory(), 1));
    states[1].messages = [{ ...message("talk-long", "lead", "产品讨论纪要\n\n" + reviewHistory(), 7), groupId: "talk" }];
  }
  if (kind === "failure") {
    main.messages = [message("blocked", "dev", "", 6, "failed"), request, message("blank", "qa", "", 2)];
    request.createdAt = main.messages[0].createdAt;
    main.runs = [
      run("blocked", "dev", request.id, "completed", 6, { reviewStatus: "pending", startedAt: request.createdAt, completedAt: request.createdAt + 4200, errorMessage: "成员工作区校验失败" }),
      run("blank", "qa", request.id, "completed", 2, { reviewStatus: "approved" }),
    ];
  }
  if (kind === "review") main.runs[1].reviewStatus = "pending";
  if (kind === "queue") {
    main.runs[1].status = "running";
    main.runs[1].completedAt = null;
    main.messages[2].status = "streaming";
    main.messages[2].content = "正在核对成员抽屉的键盘操作和关闭后的焦点位置。";
    main.queue = { running: { runId: "run-review", agentMemberId: "qa", instruction: "复核手机交互", appended: [] },
      waiting: [], pending: [], paused: false };
  }
  const limits = { cpu: 90, memory: 90, disk: 90, networkMib: 100, tokens: 100000, usdMicros: 10000000 };
  const fields = { files: [], diff: null, tests: [], artifacts: [], tokens: null };
  const settings = { heartbeatFocusSeconds: 15, heartbeatAuto: true };
  let startup = kind === "setup" ? "admin" : "ready";
  let confirmed = false;
  let username = "林晓";
  const roles = [{ adapter: "codex", name: "Codex", roleDescription: "实现需求并说明验证结果" }];
  const created = [];
  const plan = "复核手机成员列表的长职责与抽屉焦点";
  const goals = kind !== "paused" ? [] : [{
    id: "goal-mobile", groupId: "main", objective: "核实移动端是否能完整查看团队职责", status: "paused",
    budget: { maxRounds: 6, maxWallTimeMs: 3600000, maxTokens: 24000, maxNoProgressRounds: 3, maxConsecutiveFailures: 3 },
    createdAt: now - 1920000, startedAt: now - 1600000, autoAdvance: true, requireApprovalEachRound: false,
    work: { plan, priority: "normal", history: [
      { roundIndex: 0, memberId: "dev", plan, priority: "normal", action: "assign", status: "failed", summary: "未收到最终输出" },
      { roundIndex: 0, memberId: "qa", plan, priority: "normal", action: "reassign", status: "completed", summary: "已附上窄屏检查结果" },
    ] },
    rounds: [{ index: 0, tokensUsed: 24160, verdict: "progress", finishedAt: now - 60000,
      summary: "已核对成员抽屉，下轮还需复核旋转屏幕后的焦点位置。", evidence: ["手机端复核记录"] }],
    stopReason: "tokens_exhausted",
  }];
  if (kind === "setup") {
    const guide = makeState("我的引导群", "guide", "chat");
    Object.assign(guide.group, { isSystem: true, announcement: "" });
    guide.messages.push({ ...message("intro", "lead", "欢迎来到引导群", 2), groupId: "guide" });
    guide.members = guide.members.filter(member => member.id === "owner" || member.id === "lead");
    Object.assign(guide.members[1], { displayName: "Codex", ...roles[0] });
    states.splice(0, states.length, guide);
  }
  let deliveryFailure = kind === "failure";
  const received = [];
  function invoke(name, args) {
    calls.push(name);
    switch (name) {
      case "desktop_startup": return { step: startup, username, guideAccess: kind === "setup" && startup === "ready" ? (confirmed ? "project" : "empty") : null };
      case "create_desktop_admin":
        username = args.username;
        states[0].members[0].displayName = username;
        return { step: startup = "environment", username };
      case "desktop_cancel_config": return;
      case "desktop_resume_setup": return { step: startup = "environment", username };
      case "desktop_set_cli_confirmed":
        assert.equal(args.cli,"codex");
        confirmed = args.confirmed;
        return;
      case "desktop_environment": return { nodePath: "node", clis: [
        { cli: "codex", label: "Codex CLI", present: true },
        { cli: "claude", label: "Claude Code CLI", present: false },
      ], confirmedClis: confirmed ? ["codex"] : [], codexKeySet: false };
      case "finish_desktop_setup": return { step: startup = "ready", username, guideAccess: confirmed ? "project" : "empty" };
      case "bootstrap": return { groups: states.map(s => s.group) };
      case "list_group_profiles_cmd": return states.map(({ group }) => ({
        groupId: group.id, name: group.name, avatar: null, canEdit: !group.archived, canManage: true,
      }));
      case "get_group_state": return states.find(s => s.group.id === args.groupId);
      case "get_preset_roles_command": return confirmed ? roles : [];
      case "list_server_dir":
        if (args.path === "/") return { path: "/", parent: null, entries: [
          { name: "workspace", path: "/workspace", isDir: true },
        ] };
        assert.equal(args.path,"/workspace");
        return { path: "/workspace", parent: "/", entries: [] };
      case "create_group": {
        assert.ok(confirmed);
        const input = args.input;
        created.push(input);
        const state = structuredClone(states[0]);
        Object.assign(state.group, { id: "new", name: input.name, workspacePath: input.workspacePath,
          groupKind: input.groupKind, isSystem: false });
        for (const member of state.members) member.groupId = state.group.id;
        state.messages = [];
        states.push(state);
        return state;
      }
      case "list_goals": return args.groupId === "main" ? goals : [];
      case "get_run_phases":
      case "list_notifications":
      case "list_worker_profiles":
      case "list_active_runs":
      case "list_agent_git_actions":
      case "list_waiting_requests":
      case "query_experiences": return [];
      case "get_runtime_settings": return settings;
      case "check_for_update": return { enabled: false, hasUpdate: false };
      case "get_version_board": return { versions: [], waves: [], adminMemberId: "lead", canManage: true,
        git: { isGitRepo: false, headMatchesLatestTag: false, finishLastRound: false, tags: [], recentCommits: [] } };
      case "get_run_delivery": {
        if (deliveryFailure) { deliveryFailure = false; throw new Error("合成回执暂不可用"); }
        // Match groups/delivery.rs. A canned elapsed time can contradict the visible run timestamps.
        const task = main.runs.find(r => r.id === args.runId);
        assert.ok(task);
        const elapsedMs = task.completedAt == null || task.startedAt == null || task.completedAt < task.startedAt
          ? null : task.completedAt - task.startedAt;
        return { runId: args.runId, elapsedMs, adapter: { ...fields, files: [path], tests: ["12 项通过"], tokens: 720 }, reported: fields };
      }
      case "set_run_review":
        main.runs.find(r => r.id === args.runId).reviewStatus = args.decision;
        return;
      case "send_message": {
        const state = states.find(s => s.group.id === args.groupId);
        assert.ok(state && !state.group.archived);
        received.push(args);
        state.messages.push({ ...message("sent-" + received.length, args.senderMemberId, args.content, 0), groupId: args.groupId });
        return;
      }
      case "monitor_alerts": return { limits, active: ["disk"], missing: [], knownTokens: 26410,
        knownUsdMicros: null, unknownRuns: 2, incompleteCosts: 2 };
      case "runtime_metrics": return { onlineUsers: null, runnerSupported: true, tools: [
        { id: "codex", name: "Codex CLI", installed: true, members: 1, blocked: 0 },
        { id: "opencode", name: "OpenCode", installed: true, members: 1, blocked: 0 },
      ] };
      case "host_metrics": return { ts: now, cpuPct: 12.5, memory: { available: 16 * gib, total: 32 * gib },
        disk: { available: 19.6 * gib, total: 200 * gib }, receivedPerSec: 19865, sentPerSec: 13312 };
      case "search_logs": return { entries: [], total: 0, snapshot: "snapshot", expired: false };
      case "plugin:event|listen": return 1;
      case "plugin:event|unlisten": return;
      default: throw new Error("Unexpected fixture operation: " + name);
    }
  }
  return { main, calls, received, created, invoke };
}
