// A platform total must include work outside the selected group. All rows are
// inert fixtures. No scheduler, network model or installed CLI is required.
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { join } from "node:path";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyPlatformMonitor() {
  await withWebServer(async ({ start, dir, api }) => {
    const admin = { username: "root", password: secret() };
    const origin = await start({ password: admin.password });
    const groupId = "report-a";
    const marker = "Historical fixture";
    const ids = [groupId, "report-b"];
    seedProjects(dir, ids);
    const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      db.exec("PRAGMA busy_timeout=5000");
      const at = Date.UTC(2026, 3, 12, 12);
      db.exec(`INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
        VALUES('mention-me','report-a','report-a-agent','Private mention body','completed',1);
        INSERT INTO mentions VALUES('mention-me','report-a-owner');`);
      for (const id of ids) {
        db.prepare(`INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
          VALUES(?,?,?,?,'completed',?)`).run("root-" + id, id, id + "-owner", marker, at);
        db.prepare(`INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at,started_at,completed_at)
          VALUES(?,?,?,?,0,?,?,?,?)`).run("run-" + id, id, "root-" + id, id + "-agent",
          id === groupId ? "completed" : "failed", at, at, at + (id === groupId ? 40 : 80));
        const proof = { user: "seed-user-root", member: id + "-owner", group: id, run: "run-" + id,
          root: "root-" + id, sender: id + "-owner", agent: id + "-agent" };
        db.prepare("INSERT INTO run_events(id,run_id,kind,payload,seq,created_at) VALUES(?,?,'personal_dispatch',?,1,?)")
          .run("receipt-" + id, proof.run, JSON.stringify(proof), at);
      }
    } finally {
      db.close();
    }
    const browser = await chromium.launch();
    const errors = [];
    try {
      const open = accountPages({ browser, origin, errors, marker, groupId });
      for (const legacy of [false, true]) {
        const approvalId = "human-" + (legacy ? "reject" : "approve");
        const seed = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
        try {
          seed.exec("PRAGMA busy_timeout=5000");
          seed.prepare(`INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,review_status,created_at,completed_at)
            VALUES(?,'report-b','root-report-b','report-b-agent',0,'awaiting_review','pending',1,2)`).run(approvalId);
        } finally { seed.close(); }
        const page = await open(admin, legacy);
        await button(page, "通知中心").click();
        const inbox = page.getByRole("dialog", { name: "通知中心" });
        await inbox.getByRole("region", { name: "平台资源告警" }).waitFor({ state: "attached" });
        await inbox.getByText("任务已完成", { exact: true }).waitFor();
        await inbox.getByText("任务执行失败", { exact: true }).waitFor();
        await inbox.getByText("有人提到了你", { exact: true }).waitFor();
        assert.equal(await inbox.getByText("Private mention body").count(), 0);
        assert.equal(await inbox.getByText(marker).count(), 0);
        await button(inbox, "查看消息").click();
        await inbox.getByText("Private mention body", { exact: true }).waitFor();
        await button(inbox, "返回通知列表").click();
        assert.equal(await inbox.getByText("Private mention body").count(), 0);
        await button(inbox, "查看审批").click();
        await button(inbox, "批准").click();
        await button(inbox, "取消").click();
        const verb = legacy ? "拒绝" : "批准";
        await button(inbox, verb).click();
        await button(inbox, "确认" + verb).click();
        await inbox.getByText("审批决定已提交。", { exact: true }).waitFor();
        await inbox.getByText("任务已完成", { exact: true }).waitFor();
        await button(inbox, "查看审批").waitFor({ state: "detached" });
        const verify = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"), { readOnly: true });
        try {
          assert.equal(verify.prepare("SELECT status FROM task_runs WHERE id=?").get(approvalId).status,
            legacy ? "changes_requested" : "completed");
        } finally { verify.close(); }
        if (!legacy) await button(inbox, "全部已读").click();
        await inbox.getByText("0 条未读 · 最近 3 条").waitFor();
        assert.equal(await inbox.getByRole("button", { name: /重试/ }).count(), 0);
        await button(inbox, "关闭弹窗").click();
        const nav = legacy ? page.locator(".sidebar-link").filter({ hasText: "可观测" }) : page.getByTitle("可观测", { exact: true });
        await nav.click();
        const logs = page.getByRole("region", { name: "平台日志" });
        await logs.getByLabel("级别", { exact: true }).selectOption("warn");
        await logs.getByLabel("日志来源").fill("run_phase");
        const phase = legacy ? "preparing" : "streaming";
        await logs.getByLabel("搜索日志").fill(phase);
        await button(logs, "查询日志").click();
        await logs.getByText("没有匹配的日志。").waitFor();
        const writer = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
        try {
          writer.exec("PRAGMA busy_timeout=5000");
          const message = "run=00000000-0000-4000-a000-000000000010 phase=" + phase + " +5ms total=7ms";
          const row = writer.prepare("INSERT INTO logs VALUES(?, 'warn', 'run_phase', ?, ?, ?)");
          writer.exec("BEGIN IMMEDIATE");
          for (let i = 0; i < 501; i++) row.run("watch-" + phase + i, message, "PRIVATE_FIXTURE", Date.now());
          writer.exec("COMMIT");
        } finally {
          writer.close();
        }
        await logs.getByText("phase=" + phase, { exact: false }).first().waitFor({ timeout: 12000 });
        assert.equal(await logs.getByText("PRIVATE_FIXTURE").count(), 0);
        await button(logs, "下一页日志").click();
        await logs.getByText(/第 51 至 100 条/).waitFor();
        const [download] = await Promise.all([page.waitForEvent("download"), button(logs, "导出筛选结果").click()]);
        const content = await readFile(await download.path(), "utf8");
        assert.equal(content.includes("PRIVATE_FIXTURE"), false);
        const rows = JSON.parse(content);
        assert.equal(rows.length, 501);
        assert.equal(new Set(rows.map(row => row.id)).size, 501);
        assert.ok(rows.every(row => row.message.includes("phase=" + phase) && row.details === null));
        await logs.getByText(/已生成 501 条/).waitFor();
        page.once("dialog", dialog => dialog.dismiss());
        await button(logs, "清空所有日志").click();
        await logs.getByText(/第 51 至 100 条/).waitFor();
        page.once("dialog", dialog => dialog.accept());
        await button(logs, "清空所有日志").click();
        await logs.getByText("没有匹配的日志。").waitFor();
        await button(logs, "重置筛选").click();
        await logs.getByText("logs cleared by user", { exact: true }).waitFor();
        if (legacy) await button(page, "指标").click();
        const report = page.getByRole("region", { name: "全局任务监控" });
        const alerts = report.getByRole("region", { name: "监控告警" });
        await button(alerts, "查看和修改阈值").click();
        const tokens = alerts.getByLabel("Token 数量");
        assert.equal(await tokens.inputValue(), legacy ? "12000" : "1000000");
        const next = legacy ? "8000" : "12000";
        await tokens.fill(next);
        await button(alerts, "保存阈值").click();
        await button(alerts, "查看和修改阈值").waitFor();
        const after = await api("/api/metrics/alerts", { token: admin.token });
        assert.equal(after.limits.tokens, Number(next));
        const runtime = report.getByRole("region", { name: "执行环境" });
        await runtime.getByText("OpenCode", { exact: true }).waitFor();
        await api("/api/presence/heartbeat", { token: admin.token, method: "POST", body: {} });
        const health = await api("/api/metrics/runtime", { token: admin.token });
        assert.equal(health.onlineUsers, 1);
        assert.equal(health.runnerSupported, process.platform === "linux");
        const host = report.getByRole("region", { name: "面板主机" });
        await host.getByText("数据盘使用率").waitFor();
        const sample = await api("/api/metrics/host", { token: admin.token });
        assert.ok(sample.memory?.total > 0 && sample.disk?.total > 0);
        assert.ok(sample.ts > 0);
        await report.getByLabel("统计时段").selectOption("custom");
        await report.getByLabel("开始日期").fill("2026-04-11");
        await report.getByLabel("结束日期").fill("2026-04-13");
        await report.getByLabel("统计维度").selectOption("group");
        await button(report, "查询统计").click();
        await report.getByText("60 ms", { exact: true }).first().waitFor();
        assert.equal(await report.locator("summary").count(), 2);
        await report.locator("summary").filter({ hasText: "report-b" }).click();
        await report.locator("details[open]").getByText("80 ms", { exact: true }).waitFor();
        assert.equal(await report.getByText(marker).count(), 0);
        const { totals } = await api("/api/metrics/runs?from=1775865600000&to=1776124800000&by=global", { token: admin.token });
        assert.equal(totals.runs, 2);
        assert.equal(totals.unknownRuns, 2);
        await report.getByLabel("统计维度").selectOption("task");
        await button(report, "查询统计").click();
        await report.locator("summary").filter({ hasText: "run-report-a" }).click();
        await button(report, "查看执行链").click();
        const chain = report.getByRole("region", { name: "任务执行链" });
        await chain.getByText("未确认需求关联，仅展示当前运行。").waitFor();
        await chain.getByText("运行 ID · run-report-a").waitFor();
        assert.equal(await chain.getByText(marker).count(), 0);
        await button(report, "收起执行链").click();
        assert.equal(await chain.count(), 0);
        await page.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    console.log("Platform monitor OK: two groups, both layouts, local range and measured duration");
  });
}
