// Browser acceptance for the built Pages tree, including the embedded entry.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { readFile } from "node:fs/promises";

const url = new URL(process.argv[2] ?? "http://127.0.0.1:8120/");
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
try {
  for (const [width, height] of [[1440, 900], [375, 812]]) {
    const mobile = width < 720;
    const page = await browser.newPage({ viewport: { width, height }, hasTouch: mobile, isMobile: mobile });
    page.setDefaultTimeout(5000);
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    page.on("console", msg => { if (msg.type() === "error") errors.push(msg.text()); });
    page.on("request", req => {
      if (!req.url().startsWith(url.href) || !["document", "stylesheet", "script", "image"].includes(req.resourceType())) {
        errors.push(req.url());
      }
    });
    await page.goto(url.href);
    const demo = page.frameLocator("iframe");
    const button = name => demo.getByRole("button", { name, exact: true });
    const tab = name => demo.locator(".tabs").getByText(name, { exact: true }).click();
    const draft = demo.getByRole("textbox", { name: "群消息" });
    const change = async (index) => mobile
      ? demo.getByLabel("切换项目群").selectOption(String(index))
      : demo.locator(".group").nth(index).click();
    const phase = () => demo.locator(".headRight").innerText();
    const verifyLayout = async () => {
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
      assert.equal(await demo.locator("body").evaluate(el => el.scrollWidth <= innerWidth), true);
    };
    const open = page.getByRole("link", { name: /体验真实交互原型/ });
    assert.ok((await open.boundingBox()).y < height);
    await verifyLayout();
    const trial = page.locator("#start summary").first();
    await trial.click();
    assert.match(await page.locator("#trial-command").innerText(), /OHMYWORKPANEL_LOOPBACK_ONLY=1/);
    await verifyLayout();
    await trial.click();
    await draft.fill("先发普通消息");
    await button("发送消息").click();
    await open.click();
    await button("恢复示例").click();
    assert.match(await draft.inputValue(), /@阿码 @小验/);
    const typo = "@阿码 @小检 核对报名人数";
    await draft.fill(typo);
    assert.ok(await button("发送派工").isDisabled());
    assert.match(await demo.locator("#draft-note").innerText(), /未识别/);
    await draft.press("Enter");
    assert.equal(await draft.inputValue(), typo);
    assert.equal(await phase(), "待派工");
    assert.match(await demo.getByRole("log").innerText(), /先发普通消息/);
    await verifyLayout();
    await change(1);
    assert.doesNotMatch(await demo.getByRole("log").innerText(), /先发普通消息/);
    await change(0);
    assert.equal(await draft.inputValue(), typo);
    await draft.fill("@阿码 @小验 核对报名人数");
    assert.match(await demo.getByRole("status").innerText(), /派工顺序 · 阿码 → 小验/);
    await button("发送派工").click();
    assert.match(await demo.getByRole("status").innerText(), /阿码 运行中.*小验 排队中/);
    const pending = "下一轮请确认界面提示";
    await draft.fill(pending);
    await tab("成员");
    assert.match(await demo.locator("main").innerText(), /开发.*dev/);
    await tab("群聊");
    await button("完成本步 →").click();
    await button("完成本步 →").click();
    assert.equal(await phase(), "执行完成 · 待验收");
    await button("去验收").click();
    assert.ok(await button("通过验收").isDisabled());
    await demo.getByLabel("退回原因").fill("再核对一次");
    await button("退回修改").click();
    assert.equal(await phase(), "已退回");
    assert.match(await draft.inputValue(), /再核对一次/);
    assert.ok(!(await draft.inputValue()).includes(pending));
    await button("发送派工").click();
    await button("完成本步 →").click();
    await button("完成本步 →").click();
    assert.equal(await draft.inputValue(), pending);
    await tab("验收交付");
    const checks = demo.getByRole("checkbox");
    await checks.first().check();
    assert.ok(await button("通过验收").isDisabled());
    await checks.last().check();
    await demo.getByLabel("退回原因").fill("尚未确认");
    assert.ok(await button("通过验收").isDisabled());
    await demo.getByLabel("退回原因").fill("");
    await button("通过验收").click();
    assert.equal(await phase(), "已验收 · 待交付");
    await button("确认交付").click();
    assert.equal(await phase(), "已交付");
    await verifyLayout();
    const download = page.waitForEvent("download");
    await button("下载工作单").click();
    const delivered = await readFile(await (await download).path(), "utf8");
    assert.match(delivered, /再核对一次/);
    assert.ok(!delivered.includes(pending));
    await button("新建下一版").click();
    assert.equal(await draft.inputValue(), pending);
    await tab("版本回放");
    await demo.getByLabel("回放版本").selectOption("0");
    await button("下一步").click();
    assert.match(await demo.getByRole("log").innerText(), /先发普通消息/);
    await button("播放").click();
    await demo.getByRole("log").getByText(/核对报名人数/).first().waitFor();
    await button("暂停").click();
    const historical = button("下载 v1 工作单");
    assert.equal(await historical.count(), 0);
    await demo.getByLabel("回放进度").press("End");
    const replayed = page.waitForEvent("download");
    await historical.click();
    assert.equal(await readFile(await (await replayed).path(), "utf8"), delivered);
    await verifyLayout();
    await button("上一步").click();
    assert.equal(await historical.count(), 0);
    await tab("群聊");
    assert.equal(await phase(), "待派工");
    await page.locator(".collapse").click();
    await open.click();
    await button("重置").click();
    for (let i = 0; i < 5; i++) {
      await page.keyboard.press("Tab");
      assert.equal(await demo.getByRole("dialog").evaluate(el => el.contains(document.activeElement)), true);
    }
    await button("确认重置").click();
    await tab("版本回放");
    assert.equal(await demo.getByLabel("回放版本").locator("option").count(), 1);
    await page.goto(new URL("prototype/", url).href);
    await page.locator(".composer textarea").waitFor();
    assert.equal(await page.evaluate(() => localStorage.length + sessionStorage.length), 0);
    assert.deepEqual(errors, []);
    console.log(width, "homepage, assignment, revision, approval, delivery, replay and isolation passed");
    await page.close();
  }
} finally {
  await browser.close();
}
