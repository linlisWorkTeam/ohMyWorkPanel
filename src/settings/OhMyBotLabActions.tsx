import { useRef, useState, type FormEvent } from "react";
import { api } from "../api";
import { Badge, ButtonGroup, FormField, UiButton } from "../components/ui";
import {
  isSameEvaluation,
  matchesBotRequest,
  type OhMyBotEvaluationReceipt,
  type OhMyBotGroupReceipt,
  type OhMyBotProfile,
} from "./ohMyBotChannel";

const statuses = { queued: "排队中", running: "运行中", completed: "完成", failed: "失败", cancelled: "已取消" };
const errorText = (error: unknown) => error instanceof Error ? error.message : String(error);

export function OhMyBotLabActions({ profile, groupId, onGroupCreated }: {
  profile: OhMyBotProfile;
  groupId: string;
  onGroupCreated: (groupId: string, name: string) => void;
}) {
  const [name, setName] = useState("");
  const [busy, setBusy] = useState<"create" | "dispatch" | "read" | null>(null);
  const [error, setError] = useState("");
  const [created, setCreated] = useState<OhMyBotGroupReceipt | null>(null);
  const [runs, setRuns] = useState<Record<string, OhMyBotEvaluationReceipt>>({});
  const pendingCreate = useRef(new Map<string, string>());
  const pendingDispatch = useRef(new Map<string, string>());
  const run = groupId ? runs[groupId] : undefined;
  const group = profile.groups.find((item) => item.id === groupId);
  const runInProgress = run?.status === "queued" || run?.status === "running";

  const create = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const targetName = name.trim();
    if (!targetName || [...targetName].length > 40) return setError("群名须为 1–40 个字符。");
    setBusy("create");
    setError("");
    setCreated(null);
    try {
      const requestId = pendingCreate.current.get(targetName) ?? crypto.randomUUID();
      pendingCreate.current.set(targetName, requestId);
      const receipt = await api.createOhMyBotGroup(targetName, requestId);
      if (!receipt?.groupId || !receipt.agentId || receipt.groupName !== targetName ||
          !matchesBotRequest(receipt, profile, requestId, receipt.groupId)) {
        throw new Error("创建回执与测试请求不一致。");
      }
      pendingCreate.current.delete(targetName);
      const current = await api.getOhMyBot().catch(() => null);
      const persisted = current?.groups.find((item) => item.id === receipt.groupId);
      onGroupCreated(receipt.groupId, persisted?.name ?? receipt.groupName);
      setCreated(receipt);
      setName("");
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(null);
    }
  };

  const dispatch = async () => {
    if (!group || busy || runInProgress) return;
    setBusy("dispatch");
    setError("");
    try {
      const requestId = pendingDispatch.current.get(group.id) ?? crypto.randomUUID();
      pendingDispatch.current.set(group.id, requestId);
      const next = await api.startOhMyBotEvaluation(group.id, requestId);
      if (!matchesBotRequest(next, profile, requestId, group.id) || !next.runId || !next.agentId || !statuses[next.status]) {
        throw new Error("派发回执与测试请求不一致。");
      }
      pendingDispatch.current.delete(group.id);
      setRuns((previous) => ({ ...previous, [group.id]: next }));
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(null);
    }
  };

  const read = async () => {
    if (!run || busy) return;
    setBusy("read");
    setError("");
    try {
      const next = await api.readOhMyBotEvaluation(run.groupId, run.requestId);
      if (!isSameEvaluation(run, next)) throw new Error("读回的评测回执与原任务不一致。");
      setRuns((previous) => ({ ...previous, [run.groupId]: next }));
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="ohmybot-channel">
      <h3>隔离评测演练</h3>
      <p className="settings-hint">只使用内置测试数据和模拟评测，不访问真实仓库或模型。创建群不会启动评测；只有点击派发才会启动。</p>
      <form className="settings-form" onSubmit={create}>
        <FormField label="新测试群名称" required>
          <input required value={name} disabled={busy !== null} onChange={(event) => setName(event.target.value)} />
        </FormField>
        <ButtonGroup align="start">
          <UiButton type="submit" disabled={busy !== null}>
            {busy === "create" ? "正在创建…" : pendingCreate.current.has(name.trim()) ? "重试创建测试群" : "创建测试群"}
          </UiButton>
        </ButtonGroup>
      </form>
      {created && <p className="settings-hint" role="status">已创建并选择测试群「{created.groupName}」。</p>}
      <p className="settings-hint">{group ? `评测目标：${group.name}` : "请先在上方选择或创建测试群。"}</p>
      <ButtonGroup align="start">
        <UiButton type="button" variant="primary" disabled={!group || busy !== null || runInProgress} onClick={() => void dispatch()}>
          {busy === "dispatch" ? "正在派发…" : pendingDispatch.current.has(groupId) ? "重试同一次派发" : "派发模拟评测"}
        </UiButton>
        {run && <UiButton type="button" disabled={busy !== null} onClick={() => void read()}>
          {busy === "read" ? "正在读取…" : "读回评测回执"}
        </UiButton>}
      </ButtonGroup>
      {error && <p role="alert" className="ohmybot-error">{error}</p>}
      {run && (
        <div className="ohmybot-receipt" role="status">
          <Badge tone={run.status === "completed" ? "success" : run.status === "failed" ? "danger" : "neutral"}>
            {statuses[run.status]}
          </Badge>
          {run.output && <p>{run.output}</p>}
          {run.error && <p>{run.error}</p>}
          <small>运行 ID：<code>{run.runId}</code></small>
          <small>请求 ID：<code>{run.requestId}</code></small>
        </div>
      )}
    </div>
  );
}
