// BR-253. The viewer watches an actual chat while its author edits a
// profile in the other layout. No host photo or device account is needed.
import assert from "node:assert/strict";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { chromium } from "playwright-core";
import { withWebServer } from "./web-fixture.mjs";

const profile = "/api/account/profile";
const groups = "/api/groups";
const defaults = { nickname: "", avatar: null };
const nickname = "青叶🌿";

export async function verifyProfile() {
  await withWebServer(async ({ start, login, api, stop }) => {
    const password = secret();
    const origin = await start({ password });
    const root = await login("root", password);
    const token = root.token;
    const create = async name => (await api(groups, {
      token, body: { name, ownerName: "Owner", groupKind: "chat", workspacePath: "" },
    })).group;
    const shared = await create("Profiles");
    const other = await create("Private");
    const path = groups + "/" + shared.id;
    const list = path + "/account-profiles";
    const provision = accounts({ api, login, token, shared });
    const editor = await provision("author");
    const viewer = await provision("observer");
    const update = (body, status = 200) => api(profile, {
      token: editor.token, method: "PUT", body, status, label: "BR-253 update",
    });
    await update({ ...defaults, userId: viewer.user_id }, 400);
    assert.deepEqual(await api(profile, { token: editor.token }), defaults);
    await api(groups + "/" + other.id + "/account-profiles", { token: editor.token, status: 403 });
    const marker = "Original message for the profile test";
    await api("/api/messages", {
      token: editor.token, body: { groupId: shared.id, senderMemberId: editor.id, content: marker, mentionMemberIds: [] },
    });
    const browser = await chromium.launch();
    const errors = [];
    try {
      const open = accountPages({ browser, origin, errors, marker });
      const observer = await open(viewer, false);
      const page = await open(editor, true);
      const original = await page.evaluate(() => {
        const canvas = document.createElement("canvas");
        canvas.width = 96;
        canvas.height = 80;
        const ctx = canvas.getContext("2d");
        ctx.fillStyle = "green";
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        return canvas.toDataURL("image/png");
      });
      await update({ nickname, avatar: original }, 400);
      const image = { name: "sample.png", mimeType: "image/png", buffer: Buffer.from(original.split(",")[1], "base64") };
      await button(page, "设置").click();


      const account = page.getByRole("region", { name: "我的账号" });
      const dialog = page.getByRole("dialog", { name: "编辑资料" });
      async function edit() {
        await button(account, "编辑资料").click();
        const input = dialog.getByLabel("昵称", { exact: true });
        assert.equal(await input.inputValue(), "");
        await input.fill(nickname);
        await dialog.getByLabel("上传头像", { exact: true }).setInputFiles(image);
        await dialog.getByAltText("头像预览").waitFor();
      }
      await edit();
      await button(dialog, "取消").click();
      await dialog.waitFor({ state: "hidden" });
      assert.deepEqual(await api(profile, { token: editor.token }), defaults);
      await edit();
      await button(dialog, "保存资料").click();
      await page.getByText("资料已保存。", { exact: true }).waitFor();
      const name = observer.locator(".member-profile-name").filter({ hasText: nickname }).first();
      await name.waitFor();
      assert.ok((await name.textContent()).includes(editor.username));
      const avatar = observer.locator("img.member-avatar").first();
      await avatar.waitFor();
      assert.deepEqual(await avatar.evaluate(async img => {
        await img.decode();
        return [img.naturalWidth, img.naturalHeight];
      }), [64, 64]);
      const stored = await api(profile, { token: editor.token });
      assert.equal(stored.nickname, nickname);
      assert.ok(stored.avatar?.startsWith("data:image/png;base64,") && stored.avatar !== original);
      assert.deepEqual(await api(profile, { token: viewer.token }), defaults);
      const shown = (await api(list, { token: viewer.token })).find(item => item.memberId === editor.id);
      assert.ok(shown?.avatar === stored.avatar && shown?.nickname === nickname);
      assert.equal((await api("/api/auth/verify", { token: editor.token })).username, editor.username);
      for (const invalid of [
        { nickname: "x".repeat(33), avatar: null },
        { nickname: "a\nb", avatar: null },
        { nickname: "name", avatar: "https://example.invalid/avatar.png" },
        { nickname: "name", avatar: "data:image/png;base64,SGVsbG8=" },
      ]) await update(invalid, 400);
      assert.ok(JSON.stringify(await api(profile, { token: editor.token })) === JSON.stringify(stored));
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await stop();
    await start();
    assert.equal((await api(profile, { token: editor.token })).nickname, nickname);
    await api(path + "/leave", { token: editor.token, body: {} });
    await api(list, { token: editor.token, status: 403 });
    await update({ nickname: "after departure", avatar: null });
    assert.ok(!(await api(list, { token: viewer.token })).some(item => item.memberId === editor.id));
    assert.deepEqual(await update(defaults), defaults);
    console.log("Profile OK: image, two layouts, private fields, live update, restart, departure and reset");
  });
}
