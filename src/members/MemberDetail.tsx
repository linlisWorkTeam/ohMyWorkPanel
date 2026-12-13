//! 成员详情（设计 P04）：右栏详情分区，按成员类型展示事实与允许的操作。
//!
//! 移出群与清除名册分别确认，等待执行中的任务结束后生效。

import { useState } from "react";

import { ProfileAvatar } from "../accounts/MemberProfile";
import { MemberCliLimits } from "./MemberCliLimits";
import type { SetCliLimits } from "./cliLimits";
import { MemberPanelTools } from "./MemberPanelTools";
import type { SetPanelTools } from "./panelTools";
import { MemberEffort } from "./MemberEffort";
import type { SetEffort } from "./effort";
import { CliSwitch } from "./CliSwitch";
import { acceptsMemberKey, isLocalAgent, type SwitchCli } from "./memberCli";
import { WorkerProfileEditor } from "./WorkerProfileEditor";
import { CliSessionHint } from "../agents/CliSession";
import { unsupportedWorker, availableMember } from "./memberForm";
import { WorkerRemoval, type RemoveMember } from "./WorkerRemoval";
import { ProjectAdminAction, protectedAdmin } from "./projectAdmin";
import { modelsForAdapter } from "../agents/agentModels";
import { queueCounts, runsForAgentActive } from "./queueCounts";
import type { Group, Member, TaskRun } from "../types";

const KIND_LABEL: Record<string, string> = {
  user: "用户",
  agent: "Agent",
  chatbot: "聊天机器人",
};

const RUNTIME_LABEL: Record<string, string> = {
  ready: "就绪",
  unavailable: "不可用",
  retiring: "待移除",
  unknown: "待检测",
};

function formatTime(ts: number): string {
  return new Date(ts).toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

interface MemberDetailProps {
  member: Member;
  group: Group;
  runs: TaskRun[];
  detecting: boolean;
  onlineUserIds?: ReadonlySet<string>;
  onClose: () => void;
  onDetect: (member: Member) => void;
  onSetCliLimits?: SetCliLimits;
  onSetPanelTools?: SetPanelTools;
  onSetEffort?: SetEffort;
  onSwitchCli?: SwitchCli;
  configBusy?: boolean;
  canEditSecrets?: boolean;
  adminBusy?: boolean;
  onRefresh?: () => Promise<void>;
  onAdmin: (memberId: string | null) => void;
  canInvite?: boolean;
  isAdmin: boolean;
  onRemove: RemoveMember;
  onModel: (member: Member, model: string) => void;
  onApiKey: (member: Member, apiKey: string) => void;
  onError: (message: string) => void;
}

export function MemberDetail({
  member,
  group,
  runs,
  detecting,
  onlineUserIds,
  onClose,
  onDetect,
  onSetCliLimits,
  onSetPanelTools,
  onSetEffort,
  onSwitchCli,
  configBusy,
  canEditSecrets = true,
  adminBusy,
  onRefresh,
  onAdmin,
  canInvite,
  isAdmin,
  onRemove,
  onModel,
  onApiKey,
  onError,
}: MemberDetailProps) {
  const [keyDraft, setKeyDraft] = useState("");
  const [keyBusy, setKeyBusy] = useState(false);
  const activeRuns = runsForAgentActive(runs, member.id);
  const queued = queueCounts(runs, member.id);
  const isOwner = group.ownerMemberId === member.id;
  const formerUser = member.kind === "user" && !member.isActive && !member.invitePending;
  const isAdminAgent = group.adminMemberId === member.id;
  const models = modelsForAdapter(member.adapter ?? "") ?? [];
  const locked = Boolean(member.systemLocked);
  const configBlocked = configBusy || locked || (isLocalAgent(member) && (group.isSystem || activeRuns.length > 0));
  const canSetKey = canEditSecrets && !locked && acceptsMemberKey(member);
  const writable = isAdmin && !group.archived && (member.kind === "user" || availableMember(member));
  const rawWorkspace = member.workspacePath ?? "";
  const workspaceLabel = rawWorkspace.startsWith("\\\\?\\") ? rawWorkspace.slice(4) : rawWorkspace;

  const saveKey = async () => {
    if (!writable || !canSetKey || configBlocked || !keyDraft.trim() || keyBusy) return;
    setKeyBusy(true);
    try {
      await onApiKey(member, keyDraft.trim());
      setKeyDraft("");
    } catch (error) {
      onError(error instanceof Error ? error.message : String(error));
    } finally {
      setKeyBusy(false);
    }
  };

  return (
    <div className="member-detail">
      <header className="member-detail-head">
        <div className="member-detail-id">
          <span className="member-detail-avatar" style={{ background: member.avatarColor ?? "var(--lp-text-dim)" }}>
            <ProfileAvatar member={member} />
          </span>
          <div>
            <h3>{member.displayName}</h3>
            <p>
              {KIND_LABEL[member.kind] ?? member.kind}
              {member.adapter ? ` · ${member.adapter}` : ""}
              {unsupportedWorker(member) ? " · 接入已停用" : member.runtimeStatus ? ` · ${RUNTIME_LABEL[member.runtimeStatus] ?? member.runtimeStatus}` : ""}
            </p>
          </div>
        </div>
        <button type="button" className="pm-btn sm quiet" onClick={onClose}>关闭</button>
      </header>

      <div className="member-detail-badges">
        {isOwner && <span className="member-badge">群主</span>}
        {isAdminAgent && <span className="member-badge">管理员</span>}
        {locked && <span className="member-badge warn">系统锁定</span>}
        {member.invitePending && <span className="member-badge">邀请未接受</span>}
        {(activeRuns.length > 0 || queued.queued > 0) && (
          <span className="member-badge active">
            运行中 {activeRuns.length} · 排队 {queued.queued}
          </span>
        )}
      </div>

      <dl className="member-detail-grid">
        <div><dt>角色</dt><dd className="worker-role">{member.kind === "user" && member.roleDescription === "owner" ? "群主" : member.roleDescription || "—"}</dd></div>
        {member.kind === "user" && (
          <>
            <div><dt>登录账号</dt><dd className="mono">{member.authUserId || "—"}</dd></div>
            <div><dt>状态</dt><dd>{formerUser ? "已移除" : member.authUserId && onlineUserIds?.has(member.authUserId) ? "在线" : "离线"}</dd></div>
            <div><dt>邀请</dt><dd>{member.invitePending ? "待接受" : "已加入"}</dd></div>
          </>
        )}
        {member.kind === "agent" && (
          <>
            <div><dt>模型</dt><dd>{member.model || "—"}</dd></div>
            {isAdmin && <div><dt>可执行文件</dt><dd className="mono">{member.executablePath || "—"}</dd></div>}
            {isAdmin && <div><dt>工作区</dt><dd className="mono">{workspaceLabel || "（默认沙箱）"}</dd></div>}
            <div><dt>保活</dt><dd>{member.keepAlive ? "开" : "关"}{member.warmStatus ? ` · ${member.warmStatus}` : ""}</dd></div>
          </>
        )}
        {member.kind === "chatbot" && (
          <>
            <div><dt>模型</dt><dd>{member.model || "—"}</dd></div>
            <div><dt>API Key</dt><dd>{member.apiKeySet ? "已设置" : "未设置"}</dd></div>
            {isAdmin && <div><dt>API URL</dt><dd className="mono">{member.apiUrl || "—"}</dd></div>}
          </>
        )}
        <div><dt>加入时间</dt><dd>{formatTime(member.createdAt)}</dd></div>
      </dl>

      <CliSessionHint member={member} />
      <MemberCliLimits group={group} member={member} runs={runs} isAdmin={isAdmin}
        busy={configBusy || keyBusy || detecting} onSetCliLimits={onSetCliLimits} />
      <MemberPanelTools group={group} member={member} runs={runs} isAdmin={isAdmin}
        busy={configBusy || keyBusy || detecting} onSetPanelTools={onSetPanelTools} />
      <MemberEffort group={group} member={member} runs={runs} isAdmin={isAdmin}
        busy={configBusy || keyBusy || detecting} onSetEffort={onSetEffort} />
      <CliSwitch group={group} member={member} runs={runs} isAdmin={isAdmin}
        busy={configBusy || keyBusy || detecting} onSwitchCli={onSwitchCli} />
      <WorkerProfileEditor member={member} group={group} runs={runs} isAdmin={isAdmin} onRefresh={onRefresh} />
      {writable && member.kind === "agent" && (
        <div className="member-detail-actions">
          <button type="button" className="pm-btn sm" disabled={detecting || configBusy} onClick={() => onDetect(member)}>
            {detecting ? "检测中…" : "检测"}
          </button>
          {models.length > 0 && (
            <label className="member-detail-model">
              模型
              <select
                disabled={configBlocked}
                value={member.model ?? ""}
                onChange={(event) => onModel(member, event.target.value)}
              >
                <option value="">默认</option>
                {models.map((model) => (
                  <option key={model} value={model}>{model}</option>
                ))}
              </select>
            </label>
          )}
        </div>
      )}

      {writable && canSetKey && (
        <div className="member-detail-key">
          <label>
            更新 API Key
            <input
              type="password"
              autoComplete="off"
              disabled={configBlocked || keyBusy}
              value={keyDraft}
              placeholder={member.apiKeySet ? "已设置，输入新值可覆盖" : "粘贴 Key"}
              onChange={(event) => setKeyDraft(event.target.value)}
            />
          </label>
          <button type="button" className="pm-btn sm" disabled={configBlocked || keyBusy || !keyDraft.trim()} onClick={() => void saveKey()}>
            {keyBusy ? "保存中…" : "保存"}
          </button>
        </div>
      )}

      {member.runtimeStatus === "retiring" && <p role="status">待移除，当前任务继续执行，结束后生效。</p>}
      {isAdmin && member.kind !== "user" && (
        <WorkerRemoval key={member.id} group={group} member={member} onRemove={onRemove} />
      )}
      {writable && !formerUser && <div className="member-detail-actions">
        <ProjectAdminAction member={member} group={group} onAdmin={onAdmin} busy={adminBusy} />
        {member.kind === "user" && !protectedAdmin(group, member) && (member.invitePending ? (
          canInvite && <button type="button" className="pm-btn sm danger" onClick={() => onRemove(member)}>撤销邀请</button>
        ) : <button
          type="button"
          className="pm-btn sm danger"
          disabled={locked || isOwner}
          title={isOwner ? "群主不能被移除" : locked ? "系统成员不可移除" : undefined}
          onClick={() => {
            if (window.confirm(`将 ${member.displayName} 移出群？历史消息会保留。`)) onRemove(member);
          }}
        >
          移出群
        </button>)}
      </div>}

      {writable && member.kind === "user" && !formerUser && !protectedAdmin(group, member) && <p className="member-detail-hint">
        {member.invitePending ? "对方尚未接受邀请。" : "永久删除仍在成员菜单中执行（需二次确认）；此处只移出当前群。"}
      </p>}
    </div>
  );
}
