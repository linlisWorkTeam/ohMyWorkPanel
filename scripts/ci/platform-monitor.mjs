// A platform total must include work outside the selected group. All rows are
// inert fixtures. No scheduler, network model or installed CLI is required.
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { join } from "node:path";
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
      for (const id of ids) {
        db.prepare(`INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
          VALUES(?,?,?,?,'completed',?)`).run("root-" + id, id, id + "-owner", marker, at);
        db.prepare(`INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at,started_at,completed_at)
          VALUES(?,?,?,?,0,?,?,?,?)`).run("run-" + id, id, "root-" + id, id + "-agent",
          id === groupId ? "completed" : "failed", at, at, at + (id === groupId ? 40 : 80));
      }
    } finally {
      db.close();
    }
    const browser = await chromium.launch();
    const errors = [];
    try {
      const open = accountPages({ browser, origin, errors, marker, groupId });
      for (const legacy of [false, true]) {
        const page = await open(admin, legacy);
        const nav = legacy ? page.locator(".sidebar-link").filter({ hasText: "可观测" }) : page.getByTitle("可观测", { exact: true });
        await nav.click();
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
        await page.close();
      }
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    console.log("Platform monitor OK: two groups, both layouts, local range and measured duration");
  });
}
