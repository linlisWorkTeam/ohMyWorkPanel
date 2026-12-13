// BR-262. Access withdrawal remains possible while the group is read-only.
// Every mutation below uses a valid platform administrator or invitation.
import assert from "node:assert/strict";
import { join } from "node:path";
import { existsSync } from "node:fs";
import { chromium } from "playwright-core";
import { accountPages, accounts, button, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyArchivedSettings() {
  await withWebServer(async ({ start, stop, login, api, dir }) => {
    const password = secret();
    const origin = await start({ password });
    const owner = { username: "root", password, ...(await login("root", password)) };
    const groupId = "readonly";
    const base = "/api/groups/" + groupId;
    const members = base + "/members";
    const other = "/api/groups/adjacent";
    seedProjects(dir, [groupId, "adjacent"]);
    const admin = (path, options = {}) => api(path, { ...options, token: owner.token });
    const shared = (await admin(base)).group;
    const bot = "/api/members/" + shared.adminMemberId;
    const reader = await accounts({ api, login, token: owner.token, shared })("archived_guest");
    const marker = "Archive settings history";
    await admin("/api/messages", { body: {
      groupId, senderMemberId: shared.ownerMemberId, content: marker, mentionMemberIds: [reader.id],
    } });
    const invitation = displayName => ({ groupId, kind: "user", displayName, roleDescription: "CI", invite: true });
    const kept = await admin(members, { body: invitation("Later") });
    const revoked = await admin(members, { body: invitation("Revoke") });
    const preview = link => api("/api/invites/" + link.inviteToken, { label: "BR-262 preview" });
    const credentials = { username: "after_restore", password: secret(), inviteToken: kept.inviteToken };
    const archive = archived => admin(base + "/archive", { method: "PUT", body: { archived } });
    const rules = { groupId, announcement: "Original rule", conflictKeywords: [], reviewRules: [] };
    await admin(base + "/rules", { body: rules });
    await archive(true);
    const absent = join(dir, "must-not-exist");
    for (const [path, method, body] of [
      [bot + "/model", "PUT", { model: "not-saved" }],
      [bot + "/workspace", "PUT", { workspacePath: absent }],
      [base + "/workspace", "PUT", { workspacePath: absent }],
      [base + "/admin", "PUT", { memberId: shared.adminMemberId }],
      [base + "/rules", "POST", { ...rules, announcement: "blocked" }],
      [base + "/announcement", "PUT", { announcement: "blocked" }],
      [members, "POST", invitation("Not invited")],
      [members + "/" + reader.id + "/purge", "DELETE"],
    ]) await admin(path, { method, status: 403, body, label: "BR-262 " + method + " " + path });
    assert.equal(existsSync(absent), false);
    assert.deepEqual((await admin(base)).group.workspacePath, shared.workspacePath);
    const saved = await admin(base + "/rules");
    assert.equal(saved.announcement, rules.announcement);
    assert.equal(saved.canEdit, false);
    assert.equal((await preview(kept)).valid, false);
    await api("/api/auth/register", { body: credentials, status: 403 });
    // Sharing a directory must not freeze the neighboring project.
    await admin(other + "/rules", { body: { ...rules, groupId: "adjacent" } });
    const browser = await chromium.launch();
    const errors = [];
    try {
      const open = accountPages({ browser, origin, errors, marker, groupId });
      const page = await open(owner, true, true);
      page.on("dialog", dialog => dialog.accept());
      await page.getByRole("tab", { name: "设置", exact: true }).click();
      const panel = page.getByRole("region", { name: "群规则", exact: true });
      await panel.getByText("群已归档，恢复后可修改。", { exact: true }).waitFor();
      assert.ok(await panel.getByLabel("群公告", { exact: true }).isDisabled());
      await page.getByRole("tab", { name: "成员", exact: true }).click();
      await button(page, "管理邀请").click();
      const dialog = page.getByRole("dialog", { name: "管理邀请", exact: true });
      const row = name => dialog.getByRole("article", { name, exact: true });
      const remove = async (name, action) => {
        await button(row(name), action).click();
        await row(name).waitFor({ state: "detached" });
      };
      await remove("Revoke", "撤销邀请");
      await remove("archived_guest", "移出群");
      await api(base, { token: reader.token, status: 403 });
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
    await stop();
    await start();
    assert.equal((await admin(base)).group.archived, true);
    await archive(false);
    assert.equal((await preview(kept)).valid, true);
    assert.equal((await preview(revoked)).valid, false);
    const signup = await api("/api/auth/register", { body: credentials });
    assert.ok(signup.token);
    const after = await api(base, { token: signup.token });
    assert.ok(after.messages.some(m => m.content === marker));
    console.log("Archived settings OK: blocked writes, withdrawal, isolation, restart and retained invitation");
  });
}
