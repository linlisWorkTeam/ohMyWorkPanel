import { checkContextReads } from "./context-reads.mjs";
import assert from "node:assert/strict";
import console from "node:console";

// Use the ordinary dispatch path with the manager and loopback provider
// already configured by the project fixture. Never edit application data.
export async function checkKnowledge(rig, { groupId, group, manager, worker }) {
  const { api, requests, replies, hold, waiting, takeReply, waitForQueue, stop, restart, login } = rig;
  let token = await login();
  const path = "/api/experiences?groupId=" + groupId + "&query=ci-knowledge";
  const read = () => api(path, { token });
  const request = (content, explicit) => api("/api/messages", {
    token, body: { groupId, senderMemberId: "ci-goal-owner", content, mentionMemberIds: explicit ? [manager] : [] },
  });
  const apply = async (instruction, action, fields, expected) => {
    replies.push(hold);
    const { runIds } = await request(instruction, action !== "update");
    assert.equal(runIds.length, 1);
    await waitForQueue(token, waiting, group);
    const prompt = requests.at(-1).body.messages.map((m) => m.content).join("\n");
    const marker = prompt.match(/\[PROJECT_KNOWLEDGE\]\n([^\n]+)/);
    assert.ok(marker, "BR-209: manager needs an authorized project knowledge request");
    const record = JSON.parse(marker[1]);
    assert.equal(record.action, action);
    assert.equal(record.requestId, runIds[0]);
    assert.doesNotMatch(prompt, /GOAL_CHANGE|ci-checked-after-approval/);
    assert.equal((await read()).length, action === "create" ? 0 : 1);
    takeReply()("!knowledge " + JSON.stringify({ requestId: record.requestId, action, ...fields }));
    const view = await waitForQueue(token, (v) =>
      v.runs.some((r) => r.id === runIds[0] && r.status === "completed"), group);
    const message = view.messages.find((m) => m.parentRunId === runIds[0]);
    assert.ok(message?.content.includes(expected), message?.content.slice(0, 55));
    const part = await api(group + "/messages/" + message.id + "/parts/final", { token });
    assert.doesNotMatch(JSON.stringify([part, message]), /!knowledge|requestId/);
  };
  const first = { title: "ci-knowledge", content: "只使用离线安装包。", tags: "install" };
  await apply("请新增项目知识\n记录安装要求。", "create", first, "项目知识已新增");
  await stop();
  token = await restart();
  const [note] = await read();
  assert.equal(note.sourceMemberId, manager);
  assert.equal(note.content, first.content);
  await checkContextReads(rig, token, { groupId, group, manager, worker });
  const update = "请修改项目知识 " + note.id + " " + note.updatedAt + "\n补充平台要求。";
  await apply(update, "update", { ...first, content: "Windows 和 Linux 都使用离线安装包。" }, "项目知识已修改");
  const [changed] = await read();
  assert.ok(changed.updatedAt > note.updatedAt);
  assert.equal(changed.id, note.id);
  assert.match(changed.content, /Linux/);
  await apply("请删除项目知识 " + changed.id + " " + changed.updatedAt + "\n要求已撤销。",
    "delete", {}, "项目知识已删除");
  assert.deepEqual(await read(), []);
  assert.deepEqual(replies, []);
  console.log("Knowledge OK: manager request, persistence, edit, removal and private controls");
}
