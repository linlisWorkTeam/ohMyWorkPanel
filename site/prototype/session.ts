import { findMentions } from "../../src/chat/mentions";

export const roles = [
  { id: "plan", displayName: "小策", job: "产品", isActive: true, tone: "a" },
  { id: "dev", displayName: "阿码", job: "开发", isActive: true, tone: "b" },
  { id: "qa", displayName: "小验", job: "测试", isActive: true, tone: "c" },
] as const;
export const projects = [
  {
    name: "活动报名", icon: "◈", goal: "给报名页增加满员提醒，避免重复报名。",
    plan: "报名成功后显示剩余名额。名额用尽时展示「已满员」。",
    dev: "提交时锁定按钮，同一人重复提交只占一个名额。",
    qa: "核对最后一个名额、连续点击和已满员三种情况。",
  },
  {
    name: "阅读清单", icon: "▤", goal: "给阅读清单加上已读筛选。",
    plan: "提供全部、未读和已读三个视图，切换时保留排序。",
    dev: "按文章标识保存阅读状态，切换筛选时重新计算数量。",
    qa: "核对空清单、标记已读与撤销后各视图的条数。",
  },
];
export type Project = typeof projects[number];
type Role = typeof roles[number]["id"];
export const draftLimit = 500;
export function parseDraft(text: string) {
  const matches = findMentions(text, [...roles]);
  const order = [...new Set(matches.map(m => m.id as Role))];
  // Mirror the app's leading boundary. An address like dev@example.org is prose.
  const starts = new Set(matches.map(m => m.start));
  const unknown = [...text.matchAll(/(?:^|[\s，、。,.!?！？:：;；()（）])@/gu)]
    .some(m => !starts.has(m.index + m[0].length - 1));
  const error = text.length > draftLimit ? `请将草稿缩短至 ${draftLimit} 字以内（当前 ${text.length}）`
    : unknown ? "有未识别的 @ 提及，请删除或改用示例成员名，并用空格分隔。" : "";
  return { order, error };
}

export function toggleMember(text: string, name: string) {
  const matches = findMentions(text, [...roles]).filter(m => text.slice(m.start + 1, m.end) === name);
  if (!matches.length) return (text && !/\s$/u.test(text) ? text + " " : text) + "@" + name + " ";
  for (const { start, end } of matches.reverse()) text = text.slice(0, start) + text.slice(end);
  return text;
}

export type Action =
  | { type: "send"; text: string }
  | { type: "step" | "accept" | "deliver" }
  | { type: "check"; id: Role }
  | { type: "reject"; reason: string };
type Phase = "draft" | "running" | "done" | "returned" | "accepted" | "delivered";
export const labels: Record<Phase, string> = {
  draft: "待派工", running: "运行中", done: "执行完成 · 待验收",
  returned: "已退回", accepted: "已验收 · 待交付", delivered: "已交付",
};
export type Entry = { actor: Role | "me" | "guide"; text: string; phase: Phase };
export type Session = {
  phase: Phase; order: Role[]; completed: number; checked: Role[];
  task: string; attempt: number; log: Entry[];
};
export function start(project: Project): Session {
  return {
    phase: "draft", order: [], completed: 0, checked: [], task: "", attempt: 0,
    log: [{ actor: "guide", phase: "draft", text: project.goal + " 试着发送下方草稿，按 @ 顺序生成示例工作单。" }],
  };
}
export const ready = (s: Session) => s.phase === "done" && s.checked.length === s.order.length;

// One immutable event per action. A replay only reads prior snapshots.
export function advance(s: Session, action: Action, project: Project): Session {
  function record(actor: Entry["actor"], text: string, patch: Partial<Session>): Session {
    const entry = { actor, text, phase: patch.phase ?? s.phase };
    return { ...s, ...patch, log: [...s.log, entry] };
  }
  switch (action.type) {
    case "send": {
      const text = action.text.trim();
      if (!text || s.phase === "delivered") return s;
      const { order, error } = parseDraft(action.text);
      if (error) return s;
      if (!order.length) return record("me", text, {});
      if (s.phase !== "draft" && s.phase !== "returned") return s;
      return record("me", text, {
        phase: "running", task: text, order, completed: 0, checked: [], attempt: s.attempt + 1,
      });
    }
    case "step": {
      if (s.phase !== "running") return s;
      const id = s.order[s.completed];
      const completed = s.completed + 1;
      return record(id, project[id], {
        completed, phase: completed === s.order.length ? "done" : "running",
      });
    }
    case "check": {
      if (s.phase !== "done" || !s.order.includes(action.id)) return s;
      const name = roles.find(r => r.id === action.id)!.displayName;
      const remove = s.checked.includes(action.id);
      const checked = remove ? s.checked.filter(id => id !== action.id) : [...s.checked, action.id];
      return record("me", (remove ? "取消核对" : "已核对") + " · " + name, { checked });
    }
    case "reject":
      if (s.phase !== "done" || !action.reason.trim()) return s;
      return record("me", "退回修改：" + action.reason.trim(), { phase: "returned", checked: [] });
    case "accept":
      return ready(s) ? record("me", "工作单验收通过，等待手动交付。", { phase: "accepted" }) : s;
    case "deliver":
      return s.phase === "accepted"
        ? record("me", "工作单已交付到本地演示版本，可下载或回放。", { phase: "delivered" }) : s;
  }
}
