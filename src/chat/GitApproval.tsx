import { ButtonGroup, UiButton } from "../components/ui";
import type { AgentGitApproval, AgentGitItem, GroupState } from "../types";
import { RunVersion } from "../workflow/VersionScope";
import type { GitActions } from "./useAgentGitActions";

function safeDestination(value: string | null) {
  if (!value || !value.startsWith("https://") || /[?#\\\s\p{C}]/u.test(value)) return false;
  try {
    const url = new URL(value);
    return !url.username && !url.password;
  } catch {
    return false;
  }
}

function complete(item: AgentGitItem, scope: AgentGitApproval) {
  const { workspacePath, sourceBranch, sourceSha, targetBranch, targetSha, destination } = scope;
  if (![workspacePath, sourceBranch, targetBranch, item.runId, item.agentMemberId].every(
    value => value?.trim() && !/[\p{Cc}\p{Cf}]/u.test(value),
  )) return false;
  const sha = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/i;
  if (!sha.test(sourceSha)) return false;
  if (item.action === "push") return targetSha === null && safeDestination(destination);
  return item.action === "merge" && destination === null && sourceBranch !== targetBranch &&
    !!targetSha && targetSha.length === sourceSha.length && sha.test(targetSha);
}

interface Props {
  item: AgentGitItem;
  git: GitActions;
  state?: GroupState;
  name: (id: string) => string;
}

// The server binds the opaque ticket to the exact source, target and requesting run.
// Never infer permission from a successful task review, or construct a URL from chat.
export function GitApproval({ item, git, state, name }: Props) {
  const preview = item.approval;
  const ready = !!preview && complete(item, preview);
  const push = item.action === "push";
  const run = state?.runs.find(r => r.id === item.runId && r.groupId === state.group.id);
  const author = run && state?.messages.find(m => m.id === run.rootMessageId && m.groupId === run.groupId)?.senderMemberId;
  return <>
    <p>Git 单次审批 · 独立于任务审阅。批准只对本次操作有效。</p>
    {item.reason && <p className="run-warning">{item.reason}</p>}
    {ready ? <>
      <RunVersion runId={item.runId} />
      <dl className="git-approval">
        {state && <><dt>来源群</dt><dd>{state.group.name}</dd></>}
        {author && <><dt>发起人</dt><dd>{name(author)}</dd></>}
        <dt>原执行者</dt><dd>{name(item.agentMemberId)}</dd>
        <dt>原任务 ID</dt><dd><code>{item.runId}</code></dd>
        <dt>本地仓库</dt><dd><code>{preview.workspacePath}</code></dd>
        <dt>源分支</dt><dd><code>{preview.sourceBranch}</code></dd>
        <dt>源 SHA</dt><dd><code>{preview.sourceSha}</code></dd>
        {push && <><dt>推送地址</dt><dd><code>{preview.destination}</code></dd></>}
        <dt>目标分支</dt><dd><code>{preview.targetBranch}</code></dd>
        <dt>目标 SHA</dt><dd>{push ? "未知，尚未连接远端" : <code>{preview.targetSha}</code>}</dd>
      </dl>
      <p>{push
        ? "批准后才会连接预登记的远端，将源提交推送到目标分支。不会强制推送。"
        : "批准后仅将本地目标分支快进至源提交，不切换工作区。分支分叉时停止。"}
      </p>
    </> : <p className="queue-error">审批信息不完整，请刷新 Git 操作后重新核对。</p>}
    <ButtonGroup>
      <UiButton disabled={!item.id || git.busy} onClick={() => void git.update(item.id, "reject")}>拒绝本次操作</UiButton>
      {ready && <UiButton variant="primary" disabled={!item.id || git.busy} onClick={() => void git.update(item.id, "approve")}>
        {push ? "批准本次推送" : "批准本次合并"}
      </UiButton>}
    </ButtonGroup>
  </>;
}
