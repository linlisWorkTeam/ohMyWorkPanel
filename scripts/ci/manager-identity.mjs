// A restored ChatBot admin reference cannot grant project authority.
// No model or CLI process is needed to validate management decisions.
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { join } from "node:path";
import { accounts, secret } from "./account-fixture.mjs";
import { seedProjects } from "./project-fixture.mjs";
import { withWebServer } from "./web-fixture.mjs";

export async function verifyManagerIdentity() {
  await withWebServer(async ({ start, stop, dir, login, api }) => {
    const password = secret();
    await start({ password });
    const root = await login("root", password);
    const groupId = "old-project";
    const base = "/api/groups/" + groupId;
    seedProjects(dir, [groupId]);
    const shared = (await api(base, { token: root.token })).group;
    const owner = await accounts({ api, login, token: root.token, shared })("projectOwner");
    const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      db.exec("PRAGMA busy_timeout=5000");
      db.prepare("UPDATE groups SET owner_member_id=? WHERE id=?").run(owner.id, groupId);
      db.exec(`UPDATE members SET kind='chatbot' WHERE id='old-project-agent';
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
          VALUES('next-admin','old-project','agent','Next','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
          VALUES('next-admin','codex','ready',1);
        INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
          VALUES('previous','old-project','old-project-agent','prior discussion','completed',1);`);
    } finally {
      db.close();
    }
    const goal = await api(base + "/goals", {
      token: owner.token, body: { groupId, objective: "manual validation" },
    });
    const path = "/api/goals/" + goal.id;
    for (const actor of [root, owner]) {
      await api(path + "/start", {
        token: actor.token, body: {}, status: 400, label: "BR-308 ChatBot manager",
      });
      assert.equal((await api(path, { token: actor.token })).status, "draft");
    }
    await api(base + "/admin", {
      method: "PUT", token: root.token, body: { memberId: "next-admin" },
    });
    await stop();
    await start({ password });
    const { token } = await login(owner.username, owner.password);
    const snapshot = await api(base, { token });
    assert.equal(snapshot.group.adminMemberId, "next-admin");
    assert.ok(snapshot.messages.some(m => m.id === "previous" && m.content === "prior discussion"));
    assert.equal(snapshot.handoffs?.length ?? 0, 0);
    assert.equal(snapshot.runs.length, 0);
    if (process.platform === "linux") {
      assert.equal((await api(path + "/start", { token, body: {} })).status, "active");
    } else {
      await api(path + "/start", { token, body: {}, status: 400, label: "CLI requires Linux Runner" });
      assert.equal((await api(path, { token })).status, "draft");
    }
    await api(path + "/abort", { token, body: {} });
    assert.equal((await api(base, { token })).runs.length, 0);
    console.log("Manager identity OK: preserved draft, repaired owner, no synthetic handoff or automatic dispatch");
  });
}
