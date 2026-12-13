export const titles = {
  mention: "有人提到了你",
  completed: "任务已完成",
  failed: "任务执行失败",
  silence: "任务已连续 5 分钟没有输出",
};

export type InboxItem = {
  id: string;
  kind: keyof typeof titles;
  groupId: string;
  groupName: string;
  runId?: string | null;
  messageId?: string | null;
  createdAt: number;
  read: boolean;
};

export function unread(items: InboxItem[]) {
  return items.filter(item => !item.read).map(item => item.id);
}
