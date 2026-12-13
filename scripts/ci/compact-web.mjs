// BR-381, BR-382. Use a real Web session and SQLite. No external Agent.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { accounts, secret } from "./account-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

async function usable(control, name) {
  await control.waitFor();
  const { visible, width, height } = await control.evaluate(el => {
    const r = el.getBoundingClientRect();
    return {
      visible: r.left >= -1 && r.right <= innerWidth + 1 && r.top >= -1 && r.bottom <= innerHeight + 1,
      width: Math.round(r.width), height: Math.round(r.height),
    };
  });
  assert.ok(visible && width >= 44 && height >= 44, name + " must fit the screen and accept touch, got " + width + "x" + height);
}

export async function compactWeb() {
  await withWebServer(async ({ start, login, api }) => {
    const password = secret();
    const origin = await start({ password });
    const { token } = await login("root", password);
    const { group } = await api("/api/groups", {
      token, body: { name: "Touch workspace", ownerName: "Owner", groupKind: "chat", workspacePath: "" },
    });
    const guest = await accounts({ api, login, token, shared: group })("touch_guest");
    const browser = await chromium.launch();
    const errors = [];
    try {
      for (const legacy of [false, true]) {
        const page = await browser.newPage({ viewport: { width: 390, height: 740 }, hasTouch: true, serviceWorkers: "block" });
        page.setDefaultTimeout(10000);
        page.on("pageerror", e => errors.push(e.name));
        await page.route("**/*", route => new URL(route.request().url()).origin === origin
          ? route.continue() : route.abort());
        await page.goto(origin + (legacy ? "/?design=legacy" : "/"));
        await page.locator('.auth-form input[autocomplete="username"]').fill(guest.username);
        await page.locator('.auth-form input[type="password"]').fill(guest.password)
          .catch(() => { throw Error("Cannot enter temporary password"); });
        await page.locator('.auth-form button[type="submit"]').tap();
        const picker = legacy ? page.getByRole("button", { name: "群列表", exact: true })
          : page.getByTitle("打开群列表", { exact: true });
        const sidebar = page.locator(legacy ? ".wp-left" : ".pv-root .sidebar");
        const groupRow = sidebar.locator('[data-group-id="' + group.id + '"]');
        const composer = page.locator(legacy ? ".wp-composer textarea" : ".composer textarea");
        const submit = page.locator(legacy ? ".wp-composer .send-btn" : ".composer .send");
        await usable(picker, "group chooser");
        await picker.tap();
        await groupRow.tap();
        const text = legacy ? "Touch **classic**" : "Touch **preview**";
        await composer.fill(text);
        await usable(submit, "send");
        await submit.tap();
        const sent = page.locator(".md-body strong").filter({ hasText: legacy ? "classic" : "preview" });
        await sent.first().waitFor();
        await picker.tap();
        const settings = sidebar.getByRole("button", { name: "设置", exact: true });
        await settings.scrollIntoViewIfNeeded();
        await usable(settings, "settings");
        await settings.tap();
        const size = page.getByRole("combobox", { name: "字号", exact: true });
        await size.scrollIntoViewIfNeeded();
        await usable(size, "font size");
        await size.selectOption("large");
        await page.setViewportSize({ width: 820, height: 900 });
        assert.equal(await size.inputValue(), "large");
        await page.reload();
        await sent.first().waitFor();
        await usable(submit, "tablet send");
        assert.equal(await composer.evaluate(el => getComputedStyle(el).fontSize), "18px");
        assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1));
        const followUp = legacy ? "Tablet classic" : "Tablet preview";
        await composer.fill(followUp);
        await submit.tap();
        const reply = page.locator(".md-body").filter({ hasText: followUp }).first();
        await reply.waitFor();
        await page.reload();
        await reply.waitFor();
        await sent.first().waitFor();
        await page.close();
      }
      assert.deepEqual(errors, []);
      console.log("Compact Web OK: guest, phone, tablet, both layouts, settings, chat and persistence");
    } finally {
      await browser.close();
    }
  });
}
