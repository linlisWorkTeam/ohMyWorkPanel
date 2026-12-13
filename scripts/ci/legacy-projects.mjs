// Two projects in the same directory with different membership. Use the
// production routers and store, with an offline roster for the legacy data.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium } from "playwright-core";
import { withWebServer } from "./web-fixture.mjs";

const password = () => randomBytes(32).toString("hex");
const groups = "/api/groups/";
const items = "/api/roadmap-items";
const features = "/api/features";
const tasks = "/api/feature-tasks";
const controls = "/api/roadmap-orchestrations/";

function seedProjects(dir) {
  const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
  try {
    db.exec("PRAGMA busy_timeout=5000");
    for (const id of ["visible", "hidden"]) {
      db.prepare(`INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind)
        VALUES(?,?,?,?,?,1,'project')`).run(id, id, dir, id + "-owner", id + "-agent");
      db.prepare(`INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
        VALUES(?,?,'user','Owner','','',1,'seed-user-root')`).run(id + "-owner", id);
      db.prepare(`INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
        VALUES(?,?,'agent','Offline','','',1)`).run(id + "-agent", id);
      db.prepare(`INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
        VALUES(?,'mock','ready',1)`).run(id + "-agent");
    }
  } finally {
    db.close();
  }
}

async function signInReader(origin, password) {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ serviceWorkers: "block" });
    const errors = [];
    page.on("pageerror", error => errors.push(error.name));
    page.setDefaultTimeout(15000);
    await page.route("**/*", route => new URL(route.request().url()).origin === origin
      ? route.continue() : route.abort());
    await page.goto(origin + "/?design=legacy");
    await page.locator('.auth-form input[autocomplete="username"]').fill("reader");
    await page.locator('.auth-form input[type="password"]').fill(password)
      .catch(() => { throw Error("Failed to enter the temporary reader password"); });
    const [login] = await Promise.all([
      page.waitForResponse(origin + "/api/auth/login"),
      page.locator('.auth-form button[type="submit"]').click(),
    ]);
    assert.equal(login.status(), 200);
    await page.locator(".group-nav").getByRole("button", { name: /交付/ }).click();
    await page.locator(".delivery-nav").getByRole("button", { name: /路线图/ }).click();
    const panel = page.locator(".pm-panel");
    const readOnly = async () => {
      assert.equal(await panel.getByRole("button", { name: /新建|编辑|删除|一键 checklist/ }).count(), 0);
      assert.equal(await panel.locator('[draggable="true"]').count(), 0);
    };
    await panel.getByText("visible roadmap", { exact: true }).first().waitFor();
    await readOnly();
    await panel.getByRole("button", { name: "功能看板" }).click();
    await panel.getByText("visible feature", { exact: true }).first().waitFor();
    await readOnly();
    assert.deepEqual(errors, []);
    return await login.json();
  } finally {
    await browser.close();
  }
}

export async function verifyLegacyProjects() {
  await withWebServer(async ({ start, stop, login, api, dir }) => {
    const adminPassword = password();
    const origin = await start({ password: adminPassword });
    const { token } = await login("root", adminPassword);
    seedProjects(dir);
    const guestPassword = password();
    const member = await api(groups + "visible/members", {
      token, body: {
        groupId: "visible", kind: "user", displayName: "Project reader", roleDescription: "",
        loginUsername: "reader", loginPassword: guestPassword,
      },
    });
    const create = async groupId => {
      const item = await api(items, { token, body: { groupId, title: groupId + " roadmap" } });
      const feature = await api(features, { token, body: {
        groupId, title: groupId + " feature", targetRoadmapItemId: item.id, assigneeMemberId: groupId + "-agent",
      } });
      const task = await api(tasks, { token, body: { featureId: feature.id, title: groupId + " task" } });
      const base = groups + groupId + "/";
      return { groupId, item, feature, task, base };
    };
    const a = await create("visible");
    const b = await create("hidden");
    const guest = await signInReader(origin, guestPassword);
    const read = async (project, status, actor = guest.token) => {
      for (const suffix of ["roadmap-state", "roadmap", "features", "roadmap-orchestrations"]) {
        await api(project.base + suffix, { status, token: actor, label: "BR-215: " + project.groupId + " " + suffix });
      }
      await api(features + "/" + project.feature.id + "/tasks", { status, token: actor });
    };
    await read(a, 200);
    await read(b, 403);
    const board = () => api(a.base + "roadmap-state", { token });
    const before = await board();
    assert.deepEqual(before.items.map(r => r.id), [a.item.id]);
    assert.deepEqual(before.features.map(r => r.id), [a.feature.id]);
    assert.deepEqual(before.tasks.map(r => r.id), [a.task.id]);

    const denied = (path, method, body, actor = guest.token) => api(path, {
      token: actor, status: 403, method, body, label: "Legacy project operation " + method + " " + path,
    });
    for (const p of [a, b]) {
      const groupId = p.groupId;
      const attempts = [
        [items, p.item.id, { groupId, title: "new item" }],
        [features, p.feature.id, { groupId, title: "new feature" }],
        [tasks, p.task.id, { featureId: p.feature.id, title: "new task" }],
      ];
      for (const [path, id, input] of attempts) {
        await denied(path, "POST", input);
        await denied(path + "/" + id, "PUT", { title: "attempted change" });
        await denied(path + "/" + id, "DELETE");
      }
      await denied(items + "/" + p.item.id + "/start", "POST");
    }
    for (const patch of [{ targetRoadmapItemId: b.item.id }, { assigneeMemberId: "hidden-agent" }]) {
      await denied(features, "POST", { groupId: a.groupId, title: "wrong group", ...patch }, token);
      await denied(features + "/" + a.feature.id, "PUT", patch, token);
    }
    assert.deepEqual(await board(), before);
    // Stand in for a legacy paused orchestration and an old inconsistent association.
    const fixture = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
    try {
      fixture.exec("PRAGMA busy_timeout=5000");
      fixture.prepare(`INSERT INTO roadmap_orchestrations(id,group_id,roadmap_item_id,status,created_at,updated_at)
        VALUES('ci-paused','visible',?,'paused',1,1)`).run(a.item.id);
      const setTarget = fixture.prepare("UPDATE features SET target_roadmap_item_id=? WHERE id=?");
      assert.equal(setTarget.run(b.item.id, a.feature.id).changes, 1);
      try {
        const stale = await api(a.base + "roadmap-state", { token: guest.token });
        assert.equal(stale.features.length, 0);
        assert.equal(stale.tasks.length, 0);
        await denied(features + "/" + a.feature.id + "/tasks", "GET");
      } finally {
        setTarget.run(a.item.id, a.feature.id);
      }
      for (const action of ["pause", "resume", "cancel"]) {
        await denied(controls + "ci-paused/" + action, "POST");
      }
      assert.equal(fixture.prepare("SELECT status FROM roadmap_orchestrations WHERE id='ci-paused'").get().status, "paused");
      assert.equal(fixture.prepare("SELECT count(*) AS n FROM task_runs WHERE group_id IN ('visible','hidden')").get().n, 0);
    } finally {
      fixture.close();
    }
    await api(tasks + "/" + a.task.id, { token, method: "PUT", body: { done: true } });
    assert.equal((await board()).tasks[0].done, true);
    await api(groups + "visible/members/" + member.id, { method: "DELETE", token });
    await read(a, 403);
    await stop();
    await start();
    await read(a, 403, (await login("reader", guestPassword)).token);
    console.log("Legacy projects OK: scoped reads, manager-only changes, stale links, orchestration and removal");
  });
}
