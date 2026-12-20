import assert from "node:assert/strict";
import { digest, now, path, project } from "./fixture.mjs";
import { settle } from "./browser.mjs";

const phone = { width: 390, height: 844 };
const small = { width: 320, height: 640 };
const desktop = { width: 1440, height: 900 };
const button = (page, name) => page.getByRole("button", { name, exact: true });
const focusIs = async target => assert.ok(await target.evaluate(el => document.activeElement === el), "焦点未回到预期入口");
const ready = (page, text) => page.getByText(text, { exact: true }).first().waitFor();
const count = (model, op) => model.calls.filter(value => value === op).length;
async function back(page) {
  await page.locator(".backToGroup").click();
  await page.locator(".transcript").waitFor();
  assert.equal(await page.locator(".group-title h1").innerText(), project);
}

async function firstRun({ page, model, capture }) {
  await capture("admin");
  await page.locator("[name=username]").fill("demo");
  const sample = "offline-form-sample";
  await page.locator("[name=password]").fill(sample);
  await page.locator("[name=confirm]").fill("different");
  await button(page, "创建管理员").click();
  await page.getByRole("alert").waitFor();
  assert.equal(count(model, "create_desktop_admin"), 0);
  await page.locator("[name=confirm]").fill(sample);
  await button(page, "创建管理员").click();
  await ready(page, "Codex CLI");
  await button(page, "安装 Claude Code CLI").waitFor();
  for (const caption of ["完成初始化", "跳过初始化"]) {
    const control = button(page, caption);
    assert.ok(await control.isEnabled());
    assert.ok(await control.evaluate(el => {
      const box = el.getBoundingClientRect();
      return box.top >= 0 && box.bottom <= innerHeight && el.contains(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2));
    }), caption + " 不在首屏");
  }
  await capture("environment");
  await button(page, "Codex CLI 登录指引").click();
  await button(page, "复制命令").click();
  await ready(page, "登录命令已复制");
  assert.equal(await page.evaluate(() => window.copied), "codex login");
  await button(page, "跳过初始化").click();
  await button(page, "继续配置").waitFor();
  assert.equal(count(model, "bootstrap"), 0);
  await capture("empty");
  await button(page, "继续配置").click();
  await ready(page, "Codex CLI");
  assert.equal(count(model, "create_desktop_admin"), 1);
  assert.equal(count(model, "desktop_environment"), 2);
}

async function createProject({ page, model, capture }) {
  await page.locator("[name=username]").fill("demo");
  for (const name of ["password","confirm"]) await page.locator("[name=" + name + "]").fill("offline-form-sample");
  await button(page, "创建管理员").click();
  await button(page, "Codex CLI 登录指引").click();
  await button(page, "确认 Codex CLI 已登录").click();
  await button(page, "撤销 Codex CLI 登录确认").waitFor();
  await page.reload();
  await button(page, "撤销 Codex CLI 登录确认").waitFor();
  assert.equal(count(model, "create_desktop_admin"), 1);
  await capture("resume");
  await button(page, "完成初始化").click();
  await ready(page, "欢迎来到引导群");
  await capture("guide");
  assert.equal(await button(page,"群设置").count(), 0);
  await button(page,"协作演示").click();
  const tour = page.getByRole("dialog", { name: "认识协作与委派" });
  await tour.waitFor();
  await button(page,"管理员委派").click();
  await capture("tour");
  await button(page,"填入问候草稿").click();
  assert.match(await page.getByLabel("消息内容").inputValue(), /^@Codex /);
  await page.getByLabel("消息内容").fill("");
  await button(page, "创建项目群").click();
  const form = page.getByRole("dialog");
  await form.getByLabel("群名称").fill("客户端体验改进");
  const submit = button(form, "创建项目群");
  assert.ok(await submit.isDisabled());
  await capture("form");
  await form.getByRole("button", { name: /workspace/ }).click();
  await button(form, "使用此目录").click();
  assert.ok(await submit.isDisabled());
  await button(form,"Codex").click();
  assert.equal(await form.getByLabel("群管理员", { exact: true }).inputValue(), "Codex");
  await submit.scrollIntoViewIfNeeded();
  await capture("confirm");
  await submit.click();
  await form.waitFor({ state: "hidden" });
  await page.getByRole("heading", { name: /客户端体验改进/ }).waitFor();
  assert.equal(model.created.length,1);
  const [input] = model.created;
  assert.equal(input.workspacePath, "/workspace");
  assert.equal(input.groupKind, "project");
  assert.deepEqual(input.presetRoles, ["Codex"]);
  assert.equal(model.received.length,0);
  await capture("created");
}

async function invite({ page, model, capture }) {
  await capture("login");
  await button(page, "使用邀请码").click();
  await page.locator("[name=code]").fill("not a code");
  await button(page, "预览邀请").click();
  await page.getByRole("alert").waitFor();
  assert.ok(!model.calls.some(c => c.includes("/invites/")));
  await page.locator("[name=code]").fill("ux-demo");
  await button(page, "预览邀请").click();
  await button(page, "登录并加入").waitFor();
  await ready(page, "仅可使用一次，长期有效");
  await capture("invite");
  await button(page, "注册账号").click();
  await button(page, "注册并加入").waitFor();
  assert.equal(await button(page, "注册账号").getAttribute("aria-pressed"), "true");
  await button(page, "已有账号").click();
  assert.equal(count(model, "POST /api/invites/ux-demo/accept"), 0);
  await page.locator("[name=username]").fill("zhou");
  await page.locator("[name=password]").fill("offline-form-sample");
  await button(page, "登录并加入").click();
  await page.locator(".transcript").waitFor();
  await button(page, "群成员").click();
  await page.locator(".memberRow[data-online=true]").filter({ hasText: "周远" }).waitFor();
  await page.locator(".memberRow[data-online=false]").filter({ hasText: "离线" }).waitFor();
  await capture("presence");
  await button(page, "关闭群信息").click();
  await button(page, "打开群列表").click();
  await capture("guest");
  assert.equal(await page.locator("[data-group-id]").count(), 1);
  assert.equal(await page.locator("[data-group-id]").first().getAttribute("data-group-id"), "main");
  assert.equal(await page.locator(".sideLink,.group-archive-btn,.sideHeading button").count(), 0);
  assert.equal(count(model, "POST /api/invites/ux-demo/accept"), 1);
}

async function cloudAdmin({ page, model, capture }) {
  await button(page, "重新检查").waitFor();
  await capture("unavailable");
  await button(page,"重新检查").click();
  await button(page,"创建管理员").waitFor();
  await capture("claim");
  await page.locator("[name=code]").fill("sample");
  await page.locator("[name=password]").fill("offline-form-sample");
  await page.locator("[name=confirmation]").fill("different");
  await button(page,"创建管理员").click();
  await page.getByRole("alert").waitFor();
  assert.equal(count(model, "POST /api/auth/setup"),0);
  await capture("invalid");
  await page.locator("[name=confirmation]").fill("offline-form-sample");
  await button(page,"创建管理员").click();
  await page.locator(".transcript").waitFor();
  await page.locator(".sideLink").filter({ hasText:"平台日志" }).waitFor();
  assert.equal(count(model, "POST /api/auth/setup"),1);
  assert.equal(count(model, "POST /api/auth/login"),1);
  await capture("ready");
}

async function pausedGoal({ page, model, capture }) {
  await page.locator("#tabs button").filter({ hasText: "目标" }).click();
  const detail = page.getByRole("region",{ name: "目标详情" });
  await detail.getByText("已暂停", {exact:true}).waitFor();
  assert.match(await detail.innerText(), /暂停原因 · Token 预算已用尽[\s\S]*24,000 Token[\s\S]*恢复目标后才会/);
  assert.match(await page.locator(".goal-library").innerText(), /创建于.*09:52/);
  assert.match(await detail.innerText(), /结束于.*10:23/);
  assert.ok(await detail.getByLabel("自动推进").isChecked());
  await capture("reason");
  await detail.locator("summary").filter({hasText:"计划与委派记录"}).click();
  await ready(page,"未收到最终输出");
  await capture("record");
  await button(detail,"终止目标").click();
  await button(detail,"确认终止").waitFor();
  await capture("check");
  await button(detail,"取消").click();
  await button(detail,"恢复目标").waitFor();
  assert.deepEqual([...new Set(model.calls.filter(c => c.includes("goal")))], ["list_goals"]);
}

async function navigation({ page, model, capture }) {
  await button(page, "收起群列表").click();
  assert.ok(await page.locator(".sidebar").isHidden());
  await page.keyboard.press("Control+k");
  const field = page.getByRole("textbox", { name: "查找群组" });
  await field.waitFor();
  await settle(page);
  await focusIs(field);
  await field.fill("找不到的群");
  await ready(page, "没有匹配的群组");
  await capture("search");
  await button(page, "清空搜索").click();
  await focusIs(field);
  await button(page, "已归档").click();
  await page.locator("[data-group-id=archive]").click();
  await ready(page, "已归档，保留这条历史记录。");
  assert.equal(await page.locator(".composer").count(), 0);
  await capture("archive");
  await page.locator("[data-group-id=main]").click();
  await page.locator(".composer").waitFor();
  await page.locator(".sidebar .inbox-entry").click();
  await page.getByRole("dialog", { name: "通知中心" }).waitFor();
  await ready(page, "数据盘已达到提醒阈值");
  await capture("inbox");
  await page.keyboard.press("Escape");
  assert.equal(model.received.length, 0);
}

async function conversation({ page, model, capture }) {
  const last = page.locator(".transcript .message").last();
  assert.equal(await last.locator(".bubble strong").innerText(), "验收通过");
  assert.equal(await page.locator(".transcript .bubble li").count(), 2);
  assert.equal(await page.locator(".reviewState").first().innerText(), "✓ 已审阅");
  await capture("review");
  await last.getByRole("button", { name: /通过审阅/ }).click();
  await last.getByText("✓ 已审阅").waitFor();
  assert.equal(count(model, "set_run_review"), 1);
  await last.getByRole("button", { name: "交付结果" }).click();
  await ready(page, "12 项通过");
  const delivery = page.getByRole("region", { name: "交付结果" });
  assert.match(await delivery.innerText(), /1 分钟/);
  await delivery.getByRole("button", { name: /复制完整值/ }).click();
  assert.equal(await page.evaluate(() => window.copied), path);
  await capture("receipt");
  await last.locator(".chat-reply").click();
  await button(page, "提及成员").click();
  await button(page, "@OpenCode").click();
  await settle(page);
  const input = page.getByLabel("消息内容");
  await focusIs(input);
  await input.press("End");
  await page.keyboard.insertText("请补一张手机截图。");
  await input.press("Shift+Enter");
  assert.equal(model.received.length, 0);
  await page.keyboard.insertText("保留完整路径。");
  await capture("quote");
  await input.press("Enter");
  await page.locator(".message.user").last().filter({ hasText: "保留完整路径" }).waitFor();
  await settle(page);
  assert.equal(model.received.length, 1);
  assert.deepEqual(model.received[0].mentionMemberIds, ["dev"]);
  assert.equal(model.received[0].groupId, "main");
  assert.match(model.received[0].content, /^\[引用消息 review\]\n@OpenCode 请补一张手机截图。\n保留完整路径。$/);
  assert.equal(await input.inputValue(), "");
  assert.equal(await page.locator(".newMessages").count(), 0);
  await capture("sent");
}

async function members({ page, capture }) {
  const show = button(page, "群成员");
  const title = button(page, "查看完整群名 " + project);
  assert.ok(await title.locator("span").evaluate(el =>
    el.scrollHeight <= el.clientHeight + 1 && el.scrollWidth <= el.clientWidth + 1), "手机标题没有显示区分项目的后半段");
  await capture("chat");
  await title.click();
  await page.getByRole("dialog", { name: "当前群组" }).getByText(project, { exact: true }).waitFor();
  await page.keyboard.press("Escape");
  await focusIs(title);
  await show.click();
  const aside = page.getByRole("dialog", { name: "群信息" });
  const row = aside.locator(".memberRow").filter({ hasText: "Sol" });
  await row.getByText("详情", { exact: true }).waitFor();
  await capture("members");
  assert.equal(await aside.locator(".memberRow").count(), 6);
  assert.match(await aside.innerText(), /群主 · 状态未知/);
  assert.match(await aside.innerText(), /未绑定账号/);
  assert.equal(await aside.locator("[data-online=true]").count(), 0);
  await row.click();
  const dialog = page.getByRole("dialog", { name: /Sol · 成员详情/ });
  await dialog.waitFor();
  assert.match(await dialog.innerText(), /独立验收/);
  await capture("role");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  await focusIs(row);
  await page.keyboard.press("Escape");
  await aside.waitFor({ state: "hidden" });
  await focusIs(show);
  await page.keyboard.press("Control+k");
  await page.getByRole("dialog", { name: "群列表" }).waitFor();
  await focusIs(page.getByLabel("查找群组"));
  await capture("groups");
  await page.locator("[data-group-id=talk]").click();
  await ready(page, "今天有什么新想法？");
  assert.equal(await page.locator(".tabs button").count(), 2);
  await capture("empty");
}

async function failure({ page, model, capture }) {
  const rows = page.locator(".transcript .message");
  assert.match(await rows.first().innerText(), /@OpenCode/);
  const failed = rows.nth(1);
  const empty = rows.last();
  assert.match(await failed.innerText(), /执行失败[\s\S]*成员工作区校验失败/);
  assert.doesNotMatch(await failed.innerText(), /执行完成|已审阅|通过审阅/);
  assert.match(await empty.innerText(), /未提供正文[\s\S]*运行结束，待核对/);
  assert.doesNotMatch(await empty.innerText(), /执行完成|已审阅|通过审阅/);
  await capture("failure");
  await failed.getByRole("button", { name: "交付结果" }).click();
  await failed.getByText(/无法加载交付结果/).waitFor();
  await capture("unavailable");
  await button(page, "重新加载").click();
  await ready(page, "12 项通过");
  assert.match(await failed.innerText(), /运行状态 · 失败[\s\S]*4200 毫秒/);
  assert.match(await failed.getByRole("region", { name: "交付结果" }).getByRole("note").innerText(), /run-blocked[\s\S]*不能据此判定交付通过验收/);
  assert.doesNotMatch(await failed.innerText(), /已完成|已审阅/);
  await capture("retry");
  await failed.locator(".messageDetail").click();
  const detail = page.locator(".rightCard").filter({ hasText: "关联运行" });
  assert.match(await detail.innerText(), /状态：执行失败/);
  await capture("detail");
  await detail.getByRole("button", { name: /执行详情/ }).click();
  const dialog = page.getByRole("dialog", { name: /执行详情/ });
  assert.equal(await dialog.locator(".tag").first().innerText(), "执行失败");
  await capture("run");
  await button(page, "关闭执行详情").click();
  if (page.viewportSize().width <= 1020) await button(page,"关闭群信息").click();
  await empty.locator(".messageDetail").click();
  assert.match(await detail.innerText(), /状态：运行结束，待核对/);
  await detail.getByRole("button", { name: /执行详情/ }).click();
  assert.equal(await dialog.locator(".tag").first().innerText(), "运行结束，待核对");
  await button(dialog, "交付结果").click();
  await dialog.getByText("12 项通过").waitFor();
  assert.doesNotMatch(await dialog.innerText(), /已完成|执行完成|已审阅/);
  assert.match(await dialog.innerText(), /未提供正文/);
  assert.match(await dialog.innerText(), /10:21:00[\s\S]*10:22:00[\s\S]*1 分钟/);
  await capture("blank");
  assert.equal(count(model, "get_run_delivery"), 3);
  assert.equal(count(model, "set_run_review"), 0);
  assert.equal(model.received.length, 0);
}

async function history({ page, model, capture }) {
  const viewport = page.locator(".transcript");
  const position = () => viewport.evaluate(n => n.scrollTop);
  const summary = viewport.locator(".longReply summary");
  await capture("bottom");
  assert.match(await summary.innerText(), /复核结论[\s\S]*公开说明[\s\S]*展开完整原文/);
  assert.doesNotMatch(await summary.innerText(), /\*\*|\[公开说明\]|https?:\/\/|\x60/);
  assert.equal(await summary.locator("a").count(), 0);
  await summary.click();
  await viewport.getByText(/原文结束/).waitFor();
  assert.equal(await viewport.locator(".longReply a").count(), 1);
  const link = viewport.locator(".longReply a");
  assert.equal(await link.getAttribute("href"), "https://example.org/guide");
  assert.match(await link.getAttribute("rel"), /noopener/);
  const expandedAt = await viewport.locator(".longReply").evaluate(el => el.offsetTop + el.clientHeight / 2);
  await viewport.evaluate((el, at) => { el.scrollTop = at - el.clientHeight / 2; }, expandedAt);
  await settle(page);
  const reading = await position();
  await page.locator("#tabs button").filter({ hasText: "目标" }).click();
  await page.locator(".goal-library").waitFor();
  await page.locator("#tabs button").filter({ hasText: "协作" }).click();
  await viewport.waitFor();
  await settle(page);
  assert.equal(await viewport.locator(".longReply[open]").count(), 1, "查看目标后应保留展开的原文");
  assert.equal(await position(), reading, "回到展开的长文时不应丢失阅读位置");
  await viewport.locator(".messageRefs summary").click();
  for (const [value, feedback] of [[path, "已复制完整路径"], [digest, "已复制 SHA-256"]]) {
    await viewport.locator(".messageRefs button").filter({ hasText: value }).click();
    assert.equal(await page.evaluate(() => window.copied), value);
    await ready(page, feedback);
  }
  assert.equal(await page.getByText("已复制完整路径", { exact: true }).count(), 0);
  assert.equal(await page.locator(".toast.show").count(), 0);
  await capture("reference");
  await viewport.locator(".longReply summary").click();
  const backgrounds = new Set();
  for (const fraction of [0, .5, 1]) {
    await viewport.evaluate((el, v) => { el.scrollTop = (el.scrollHeight - el.clientHeight) * v; }, fraction);
    await settle(page);
    backgrounds.add(await viewport.evaluate(n => getComputedStyle(n).backgroundColor));
  }
  assert.equal(backgrounds.size, 1);
  await viewport.evaluate(el => { el.scrollTop = 327; });
  await settle(page);
  const at = await position();
  assert.ok(at > 0);
  model.main.messages.push({ ...model.main.messages.at(-1), id: "arrival", createdAt: now, content: "已收到新的复核意见。" });
  await page.evaluate(() => window.emitChat({ kind: "refresh", groupId: "main" }));
  await ready(page, "已收到新的复核意见。");
  await page.locator(".newMessages").waitFor();
  assert.equal(await position(), at);
  await capture("arrival");
  await page.locator("#tabs button").filter({ hasText: "目标" }).click();
  await page.locator(".goal-library").waitFor();
  await page.locator("#tabs button").filter({ hasText: "协作" }).click();
  await viewport.waitFor();
  await settle(page);
  assert.equal(await position(), at, "查看目标后返回时应保留阅读位置");
  await page.locator(".newMessages").click();
  assert.ok(await viewport.evaluate(n => Math.abs(n.scrollHeight - n.clientHeight - n.scrollTop) <= 1));
  const long = viewport.locator(".message").filter({ has: page.locator(".longReply") });
  await button(long, "复制原文").click();
  assert.equal(await page.evaluate(() => window.copied), model.main.messages.find(m => m.id === "long").content);
  await summary.click();
  await viewport.locator(".longReply[open]").waitFor();
  await page.keyboard.press("Control+k");
  await page.locator("[data-group-id=talk]").click();
  await viewport.locator(".replyExcerpt").filter({ hasText: "产品讨论纪要" }).waitFor();
  assert.equal(await viewport.locator(".longReply[open],.newMessages").count(), 0);
  assert.doesNotMatch(await viewport.innerText(), /已收到新的复核意见/);
}

async function monitor({ page, capture }) {
  if (page.viewportSize().width <= 720) await button(page, "打开群列表").click();
  await page.locator(".sideLink").filter({ hasText: "平台日志" }).click();
  await ready(page, "90.2%");
  assert.ok(await page.locator(".inspector").isHidden());
  assert.ok(await page.locator("#tabs").isHidden());
  await page.getByRole("region", { name: "执行环境" }).getByText("本机单用户").waitFor();
  const high = page.locator(".usage-summary [data-high=true]");
  assert.equal(await high.count(), 1);
  assert.match(await high.innerText(), /数据盘使用率[\s\S]*90.2%/);
  assert.match(await page.locator(".monitor-alerts").innerText(), /估算费用未知/);
  assert.match(await page.locator(".trigger-values").innerText(), /数据盘 90\.2% · 阈值 90% · 可用/);
  await capture("monitor");
  await button(page, "查看和修改阈值").click();
  const cost = page.getByLabel("估算费用（美元）");
  await cost.fill("0.0000001");
  assert.ok(await button(page, "保存阈值").isDisabled());
  await capture("invalid");
  await cost.fill("0.000001");
  assert.ok(await button(page, "保存阈值").isEnabled());
  await button(page, "取消修改").click();
  await back(page);
  assert.equal(await page.locator(".message").count(), 3);
}

async function settings({ page, capture }) {
  if (page.viewportSize().width <= 720) await button(page, "打开群列表").click();
  await page.locator(".profile button").click();
  await ready(page, "输入行为");
  await button(page, "深色").click();
  await page.getByLabel("字号").selectOption("large");
  await page.getByLabel("界面密度").selectOption("compact");
  await capture("settings");
  await back(page);
  await settle(page);
  assert.equal(await page.locator(".bubble").first().evaluate(el => getComputedStyle(el).fontSize), "18px");
  assert.equal(await page.locator(".message").last().evaluate(el => getComputedStyle(el).marginBottom), "8px");
  await page.reload();
  await page.locator(".transcript").waitFor();
  assert.equal(await page.locator("html").getAttribute("data-theme"), "noir");
  assert.equal(await page.locator("html").getAttribute("data-reading"), "large");
  for (const selector of [".runLine", ".chat-reply", ".reviewState"]) {
    assert.ok(await page.locator(selector).first().evaluate(el => parseFloat(getComputedStyle(el).fontSize) >= 15), selector);
  }
  await capture("large");
}

async function queue({ page, model, capture }) {
  await ready(page, "管理队列");
  if (page.viewportSize().width <= 1020) await button(page, "群成员").click();
  await page.locator(".rightTabs button").filter({ hasText: "队列" }).click();
  const card = page.locator("#rightContent .rightCard");
  assert.match(await card.innerText(), /Sol[\s\S]*运行中/);
  assert.doesNotMatch(await card.innerText(), /等待执行/);
  await capture("queue");
  await card.getByRole("button", { name: /执行详情/ }).click();
  await button(page, "取消运行").waitFor();
  assert.match(await page.locator(".run-summary").innerText(), /原始需求[\s\S]*请调整手机端[\s\S]*正在核对成员抽屉[\s\S]*未上报/);
  await capture("running");
  await button(page, "关闭执行详情").click();
  assert.equal(count(model, "cancel_run"), 0);
}

async function pages({ page, capture }) {
  for (const [name, key] of [["交付", "versions"], ["目标", "goals"], ["项目知识", "knowledge"], ["场景", "scene"]]) {
    const tab = page.locator("#tabs button").filter({ hasText: name });
    await tab.click();
    await page.locator("#tabs button.active").filter({ hasText: name }).waitFor();
    await page.locator("#content").getByRole("heading").first().waitFor();
    await capture(key);
  }
  if (page.viewportSize().width <= 720) await button(page, "打开群列表").click();
  await page.locator(".sideLink").filter({ hasText: "Agent 环境" }).click();
  await page.locator(".configGrid").waitFor();
  await capture("agents");
}

async function catalogue({ page, capture }) {
  await capture("light");
  await button(page, "切换深色主题").click();
  await button(page, "成员").click();
  await ready(page, "当前选择 · 成员");
  await capture("dark");
  const preview = button(page, "预览");
  await preview.click();
  const dialog = page.getByRole("dialog", { name: "群名称预览" });
  await dialog.waitFor();
  await capture("modal");
  await page.keyboard.press("Shift+Tab");
  await focusIs(button(dialog, "返回"));
  await page.keyboard.press("Tab");
  await focusIs(button(dialog, "关闭弹窗"));
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  await focusIs(preview);
  await button(page, "清空").click();
  assert.ok(await preview.isDisabled());
}

async function panelShortcuts({ page, capture }) {
  await button(page, "群成员").click();
  await page.getByRole("dialog", { name: "群信息" }).waitFor();
  await page.keyboard.press("Control+k");
  await settle(page);
  await focusIs(page.getByLabel("查找群组"));
  await capture("focus");
  await button(page, "手机预览").click();
  const frame = page.locator(".app.phone");
  await frame.waitFor();
  await settle(page);
  assert.ok(await page.locator(".transcript").evaluate(el =>
    Math.abs(el.scrollHeight - el.clientHeight - el.scrollTop) < 2), "切换预览后最新一条消息应可见");
  await capture("preview");
  for (const [open, name] of [["群成员", "群信息"],["打开群列表","群列表"]]) {
    await button(page,open).click();
    const drawer = page.getByRole("dialog",{name,exact:true});
    await drawer.waitFor();
    const [outer, inner] = await Promise.all([frame.boundingBox(),drawer.boundingBox()]);
    assert.ok(inner.x >= outer.x && inner.y >= outer.y && inner.x + inner.width <= outer.x + outer.width &&
      inner.y + inner.height <= outer.y + outer.height, "抽屉脱离手机预览");
    if (name === "群信息") await capture("drawer");
    await page.keyboard.press("Escape");
    await drawer.waitFor({state:"hidden"});
    await focusIs(button(page,open));
  }
  await page.keyboard.press("Escape");
  await frame.waitFor({state:"hidden"});
  await button(page, "群成员").click();
  await page.setViewportSize({ width: 1100, height: 820 });
  await page.getByRole("dialog", { name:"群信息" }).waitFor({state:"hidden"});
  await page.locator(".inspector").waitFor();
  assert.ok(await page.locator("main").evaluate(el => !el.inert));
}

async function viewport({ page, capture }) {
  await page.locator(".transcript .bubble").last().waitFor();
  assert.equal(await page.locator(".sidebar").isVisible(), page.viewportSize().width > 720);
  assert.equal(await page.locator(".inspector").isVisible(), page.viewportSize().width > 1020);
  await capture("chat");
}

// Frame lists are explicit. Dropping a step, or emitting a frame twice, cannot yield a pass.
const task = (id, title, options, run, keys) => ({ id, title, options: { ...desktop, ...options }, run, keys: keys.split(" ") });
export const journeys = [
  task("components", "组件目录、主题与键盘弹窗", { kind: "catalogue", width: 1200, height: 840 }, catalogue, "light dark modal"),
  task("components-phone", "手机组件目录", { kind: "catalogue", ...phone }, catalogue, "light dark modal"),
  task("bootstrap", "桌面创建管理员、登录引导、跳过再继续", { ...phone, kind: "setup" }, firstRun, "admin environment empty"),
  task("new", "确认登录、重启、引导群演示、选目录建群", { kind: "setup" }, createProject, "resume guide tour form confirm created"),
  task("new-phone", "手机宽度恢复设置与建立项目群", { ...phone, kind: "setup" }, createProject, "resume guide tour form confirm created"),
  task("web", "网页输入邀请码、登录并核对访客权限", { ...phone, web: true }, invite, "login invite presence guest"),
  task("cloud", "网页初次设置、服务重试与管理员登录", { kind: "cloud", web: true }, cloudAdmin, "unavailable claim invalid ready"),
  task("paused", "暂停原因、自动推进设置、委派历史与取消终止", { kind: "paused" }, pausedGoal,"reason record check"),
  task("paused-phone", "手机查看已暂停目标，取消终止", { ...phone, kind: "paused" }, pausedGoal,"reason record check"),
  task("navigation", "收起侧栏、搜索、查归档与通知", desktop, navigation, "search archive inbox"),
  task("send", "审阅、交付、引用、提及与换行发送", { kind: "review" }, conversation, "review receipt quote sent"),
  task("mobile", "查看长职责、逐层退出、切换群组", phone, members, "chat members role groups empty"),
  task("narrow", "小屏深色抽屉和键盘返回", { ...small, dark: true }, members, "chat members role groups empty"),
  task("error", "同秒派单和失败、空交付、重读回执", { kind: "failure", width: 1280, height: 810, dark: true },
    failure, "failure unavailable retry detail run blank"),
  task("error-phone", "手机失败回执与详情一致", { ...phone, kind: "failure" }, failure, "failure unavailable retry detail run blank"),
  task("history", "历史阅读、复制路径与校验值、刷新", { kind: "history" }, history, "bottom reference arrival"),
  task("history-phone", "手机长文与消息到达", { ...phone, kind: "history", dark: true }, history, "bottom reference arrival"),
  task("platform", "告警、阈值校验与返回协作", desktop, monitor, "monitor invalid"),
  task("platform-phone", "手机监控与取消编辑", phone, monitor, "monitor invalid"),
  task("preferences", "深色、大字号、紧凑间距与重载", desktop, settings, "settings large"),
  task("preferences-phone", "手机设置与阅读偏好", phone, settings, "settings large"),
  task("active", "运行状态、队列与只读详情", { kind: "queue" }, queue, "queue running"),
  task("active-phone", "手机查看执行中任务", { ...phone, kind: "queue" }, queue, "queue running"),
  task("project", "交付、目标、知识、场景和 Agent 环境", desktop, pages, "versions goals knowledge scene agents"),
  task("project-phone", "手机切换群内各页", phone, pages, "versions goals knowledge scene agents"),
  task("panel", "平板搜索焦点、桌面手机预览与抽屉边界", { width:800, height:820 }, panelShortcuts, "focus preview drawer"),
  task("landscape", "横屏手机与桌面双倍缩放下的阅读区", { width: 640, height: 360 }, viewport, "chat"),
  ...[320, 720, 721, 1020, 1024, 1280, 1440].map(width =>
    task("layout-" + width, "窗口宽度 " + width, { width, height: width === 320 ? 568 : width === 1440 ? 900 : 768,
      touch: width <= 721 || width === 1280 }, viewport, "chat")),
];
