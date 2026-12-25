import { expect, it } from "vitest";
import { advance, draftLimit, parseDraft, projects, start, toggleMember, type Action, type Session } from "./session";

const project = projects[0];
const act = (s: Session, a: Action) => advance(s, a, project);
const draft = start(project);
const running = act(draft, { type: "send", text: "@小验 @阿码 @小验 核对名额" });
const first = act(running, { type: "step" });
const done = act(first, { type: "step" });

it("queues distinct mentions in message order and keeps ordinary chat separate", () => {
  expect(act(draft, { type: "send", text: "你好" }).phase).toBe("draft");
  expect(running.order).toEqual(["qa", "dev"]);
  expect(first.log.at(-1)?.actor).toBe("qa");
  expect(act(first, { type: "send", text: "@小策" })).toBe(first);
  expect(done.phase).toBe("done");
  expect(running.log).toHaveLength(2);
});
it("requires individual checks, explicit acceptance, then a single delivery", () => {
  const partial = act(done, { type: "check", id: "qa" });
  const reviewed = act(partial, { type: "check", id: "dev" });
  for (const s of [draft, running, done, partial, reviewed]) {
    expect(act(s, { type: "deliver" })).toBe(s);
    if (s !== reviewed) expect(act(s, { type: "accept" })).toBe(s);
  }
  expect(act(reviewed, { type: "check", id: "plan" })).toBe(reviewed);
  const accepted = act(reviewed, { type: "accept" });
  expect(accepted.phase).toBe("accepted");
  const shipped = act(accepted, { type: "deliver" });
  expect(shipped.phase).toBe("delivered");
  expect(act(shipped, { type: "deliver" })).toBe(shipped);
});
it("clears approval evidence on return and retains prior feedback", () => {
  const returned = act(act(done, { type: "check", id: "qa" }), { type: "reject", reason: "补边界" });
  expect(act(returned, { type: "accept" })).toBe(returned);
  const next = act(returned, { type: "send", text: "@小策 补边界" });
  expect(next.checked).toEqual([]);
  expect(next.attempt).toBe(2);
  expect(next.log.at(-2)?.text).toContain("补边界");
});

it("never dispatches a subset or silently posts invalid mentions", () => {
  for (const text of ["@小检", "@小验 @阿码哥", "通知：@小策，@小检", " @ ", "@小验" + " ".repeat(draftLimit)]) {
    expect(parseDraft(text).error).not.toBe("");
    expect(act(draft, { type: "send", text })).toBe(draft);
  }
  expect(parseDraft("dev@example.org，@小验。@小策 @小验")).toEqual({ order: ["qa", "plan"], error: "" });
});

it("toggles only matching tokens without rewriting similar names or addresses", () => {
  const text = "@阿码，@阿码哥 abc@阿码.test\n第 2 行 @阿码";
  expect(toggleMember(text, "阿码")).toBe("，@阿码哥 abc@阿码.test\n第 2 行 ");
  expect(parseDraft(toggleMember("@小验 试一试", "小策")).order).toEqual(["qa", "plan"]);
});
