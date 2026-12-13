export const titles = {
  version_acceptance: "版本待终验",
  goal_acceptance: "目标待终验",
  goal_completed: "目标已完成",
  goal_aborted: "目标已停止",
  question: "Agent 等待你澄清需求",
  review: "交付待人工审批",
  mention: "有人提到了你",
  completed: "任务已完成",
  failed: "任务执行失败",
  login_expired: "任务失败，CLI 登录已过期",
  silence: "任务已连续 5 分钟没有输出",
};

export type InboxItem = {
  id: string;
  kind: keyof typeof titles;
  groupId: string;
  groupName: string;
  runId?: string | null;
  objectId?: string | null;
  messageId?: string | null;
  createdAt: number;
  read: boolean;
};

export function unread(items: InboxItem[]) {
  return items.filter(item => !item.read).map(item => item.id);
}

export function destination(item: InboxItem) {
  switch (item.kind) {
    case "login_expired": return ["查看登录提示", "运行 " + item.runId];
    case "mention": return ["查看消息", "消息 " + item.messageId];
    case "review": return ["查看审批", "运行 " + item.runId];
    case "question": return ["查看问题", "版本 " + item.objectId];
    case "version_acceptance": return ["查看版本", "版本 " + item.objectId];
    case "goal_completed":
    case "goal_aborted":
    case "goal_acceptance": return ["查看目标", "目标 " + item.objectId];
    default: return ["查看运行", "运行 " + item.runId];
  }
}
