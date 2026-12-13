// BR-257. The viewer only belongs to the project. Giving that project
// the same name as the owner's private chat must not join their identities.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { accounts, accountPages, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

const list = "/api/group-profiles";
const groups = "/api/groups";
const item = (page, id) => page.locator('[data-group-id="' + id + '"]').first();

export async function verifyGroupProfile() {
  await withWebServer(async ({ start, stop, login, dir, api }) => {
    const password = secret();
    const origin = await start({ password });
    const owner = { username: "root", password, ...(await login("root", password)) };
    const { group: other } = await api(groups, {
      token: owner.token, body: { name: "同名项目", ownerName: "Owner", groupKind: "chat", workspacePath: "" },
    });
    seedProjects(dir, ["profile-project"]);
    const { group: shared } = await api(groups + "/profile-project", { token: owner.token });
    const base = groups + "/" + shared.id;
    const member = await accounts({ api, login, token: owner.token, shared })("visitor");
    const update = (actor, body, status = 200, id = shared.id) => api(groups + "/" + id + "/profile", {
      method: "PUT", token: actor.token, body, status, label: "BR-257 update",
    });
    const read = async (actor, id = shared.id) => (await api(list, { token: actor.token }))
      .find(row => row.groupId === id);
    const original = { name: shared.name, avatar: null };
    await update(member, original, 403);
    await update(member, original, 403, other.id);
    assert.equal(await read(member, other.id), undefined);
    assert.deepEqual(await read(member), { groupId: shared.id, ...original, canEdit: false, canManage: false });
    const marker = "History must survive a rename";
    const before = await api("/api/messages", {
      token: owner.token, body: { groupId: shared.id, senderMemberId: shared.ownerMemberId, content: marker, mentionMemberIds: [member.id] },
    });
    const errors = [];
    const browser = await chromium.launch();
    let saved;
    try {
      const open = accountPages({ browser, origin, errors, marker, groupId: shared.id });
      const viewer = await open(member, true);
      const editor = await open(owner, false);
      const region = page => page.getByRole("region", { name: "群资料", exact: true });
      const openEditor = page => button(region(page), "编辑群资料");
      await viewer.getByRole("tab", { name: "设置", exact: true }).click();
      await region(viewer).waitFor();
      assert.equal(await openEditor(viewer).count(), 0);
      await editor.getByTitle("群设置", { exact: true }).click();
      const file = await editor.evaluate(() => {
        const canvas = document.createElement("canvas");
        canvas.width = 80;
        canvas.height = 72;
        const ctx = canvas.getContext("2d");
        ctx.fillStyle = "red";
        ctx.fillRect(0, 0, 80, 72);
        return canvas.toDataURL().split(",")[1];
      });
      const box = region(editor);
      const name = box.getByLabel("群名称", { exact: true });
      await openEditor(editor).click();
      await name.fill("取消的名称");
      await button(box, "取消").click();
      assert.equal((await read(owner)).name, shared.name);
      await openEditor(editor).click();
      assert.equal(await name.inputValue(), shared.name);
      await name.fill("  " + other.name + "  ");
      await box.getByLabel("上传群头像", { exact: true }).setInputFiles({
        name: "group.png", mimeType: "image/png", buffer: Buffer.from(file, "base64"),
      });
      await box.getByAltText("群头像预览").waitFor();
      await button(box, "保存群资料").click();
      await box.getByText("群资料已保存。", { exact: true }).waitFor();
      saved = await read(owner);
      assert.ok(saved.canEdit && saved.name === other.name && saved.avatar?.startsWith("data:image/png;base64,"));
      assert.equal((await read(owner, other.id)).avatar, null);
      for (const page of [viewer, editor]) {
        const entry = item(page, shared.id);
        await entry.locator("img.group-profile-avatar").waitFor({ state: "attached" });
        assert.ok((await entry.textContent()).includes(other.name));
        await page.locator("h1").filter({ hasText: other.name }).first().waitFor({ state: "attached" });
      }
      assert.equal(await item(editor, other.id).locator("img.group-profile-avatar").count(), 0);
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await update(owner, { name: "not committed", avatar: "https://example.invalid/icon" }, 400);
    await update(owner, { ...original, groupId: other.id }, 400);
    await update(owner, { name: " ", avatar: null }, 400);
    await stop();
    await start();
    assert.ok(JSON.stringify(await read(owner)) === JSON.stringify(saved));
    const after = await api(base, { token: member.token });
    assert.equal(after.group.name, other.name);
    assert.equal(after.group.workspacePath, shared.workspacePath);
    assert.ok(after.messages.some(m => m.id === before.message.id && m.content === marker));
    assert.equal((await update(owner, original)).avatar, null);
    assert.equal((await update(owner, { name: "更新普通群", avatar: null }, 200, other.id)).name, "更新普通群");
    await api(base + "/archive", { token: owner.token, method: "PUT", body: { archived: true } });
    await update(owner, original, 403);
    assert.equal((await read(owner)).canEdit, false);
    assert.equal((await read(owner)).canManage, true);
    console.log("Group profiles OK: roles, two layouts, same name, avatar, history, restart and archive");
  });
}
