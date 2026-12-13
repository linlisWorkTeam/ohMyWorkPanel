const roles = {
  dispatch: "用户派发", delegate: "委派", summary: "委派汇总", review: "审查", decision: "管理员决策",
  collaboration: "协作请求", goal: "目标轮次", unknown: "运行",
};
const states = {
  queued: "排队中", running: "执行中", completed: "已完成", cancelled: "已取消",
  failed: "失败", interrupted: "中断", rejected: "已驳回", paused: "暂停", awaiting_review: "待审查", unknown: "状态未知",
};
const steps = {
  starting: "启动", preparing: "准备", cli_spawn: "启动 CLI", awaiting_first_token: "等待首个 Token",
  streaming: "输出中", finalizing: "收尾", failed: "失败", awaiting_review: "待审查", completed: "完成",
};

export type Trace = {
  linked: boolean;
  nodes: Array<{
    id: string; member: string; status: keyof typeof states; role: keyof typeof roles;
    parent: string | null; retryOf: string | null;
    createdAt: number; startedAt: number | null; completedAt: number | null;
    phases: Array<{ name: keyof typeof steps; at: number }>;
  }>;
};
export const traceLabels = { roles, states, steps };
