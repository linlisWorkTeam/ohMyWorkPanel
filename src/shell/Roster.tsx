import { useEffect, useState, type JSX } from "react";
import { ProfileAvatar, ProfileName } from "../accounts/MemberProfile";
import { displayedModel, editableModel, modelSuggestions } from "../members/modelChoice";
import { ContextActionMenu, useLongPress, type ActionItem } from "../components/ContextActionMenu";
import { adminAction, protectedAdmin } from "../members/projectAdmin";
import { roleSummary } from "../members/workerProfile";
import { acceptsMemberKey, isLocalAgent, memberConfigKey } from "../members/memberCli";
import { unsupportedWorker, availableMember, canDetectMember, blockedRuntime, memberRosterAction } from "../members/memberForm";
import { canRemoveWorker } from "../members/retirement";
import { agentBusyLabel, queueCounts, runsForAgentActive } from "../members/queueCounts";
import type { Group, Member, TaskRun } from "../types";

export type RosterProps = {
  members: Member[];
  group: Group;
  runs: TaskRun[];
  detectingId?: string | null;
  onlineUserIds?: ReadonlySet<string>;
  askMode?: boolean;
  configuring?: ReadonlySet<string>;
  adminBusy?: boolean;
  onAdmin: (id: string | null) => void;
  canInvite?: boolean;
  canManageMembers: boolean;
  onRemove: (member: Member, purge?: boolean) => void;
  onDetect: (member: Member) => void;
  onModel: (member: Member, model: string) => void;
  canChangeRun: (run: TaskRun) => boolean;
  onCancelRun: (run: TaskRun) => void;
  onOpenDsh?: (member: Member) => void;
  onEditApiKey?: (member: Member, apiKey: string) => void;
  onEditApiUrl?: (member: Member, apiUrl: string) => void;
  onOpenDetail?: (member: Member) => void;
};

export function Roster(props: RosterProps): JSX.Element {
  const { members } = props;
  const canManageMembers = props.canManageMembers && !props.group.archived;
  return (
    <div className="wp-roster">
      {canManageMembers && <p className="wp-roster-hint">右键或长按成员：检测 / 设管理 / 移除（行上不摊按钮）</p>}
      {members.map((member) => (
        <RosterRow key={JSON.stringify([memberConfigKey(member), member.model])} {...props} member={member} canManageMembers={canManageMembers} />
      ))}
    </div>
  );
}

function RosterRow({
  member,
  group,
  runs,
  detectingId,
  onlineUserIds,
  askMode,
  configuring,
  adminBusy,
  onAdmin,
  canInvite,
  canManageMembers,
  onRemove,
  onDetect,
  onModel,
  canChangeRun,
  onCancelRun,
  onOpenDsh,
  onEditApiKey,
  onEditApiUrl,
  onOpenDetail,
}: RosterProps & { member: Member }): JSX.Element {
  const detecting = detectingId === member.id;
  const online =
    member.isActive && member.kind === "user" && !!member.authUserId && !!onlineUserIds?.has(member.authUserId);
  const rowAskMode = Boolean(askMode) && member.id === group.adminMemberId;
  const isAdmin = group.adminMemberId === member.id;
  const modelName = displayedModel(member.model);
  const modelOptions = modelSuggestions(member.adapter);
  const counts = queueCounts(runs, member.id);
  const busy = agentBusyLabel(counts);
  const responding = busy != null;
  const [queueOpen, setQueueOpen] = useState(false);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  useEffect(() => {
    if (!responding) setQueueOpen(false);
  }, [responding]);
  const activeRuns = queueOpen ? runsForAgentActive(runs, member.id) : [];
  const idleRuntime =
    member.runtimeStatus === "ready" ? "已就绪" : blockedRuntime(member)?.label ?? "待检测";
  const statusText = member.kind === "agent"
    ? `${member.adapter}${modelName ? ` · ${modelName}` : ""}`
    : member.kind === "chatbot"
      ? `${member.adapter ?? "chatbot"} · ${modelName || "默认模型"}`
      : member.invitePending
        ? "邀请未接受"
        : member.roleDescription || "本地成员";
  const stateLabel = member.kind === "user"
    ? (online ? "在线" : member.invitePending ? "等待" : "离线")
    : member.runtimeStatus === "retiring" ? "待移除" : !member.isActive ? "已停用" : unsupportedWorker(member) ? "接入已停用" : detecting ? "检测中" : busy ? "执行中" : idleRuntime;
  const stateKind = unsupportedWorker(member) ? "bad" : detecting ? "" : busy ? "busy" : blockedRuntime(member) ? "bad" : online || member.runtimeStatus === "ready" ? "ok" : "";
  const editable = canManageMembers && availableMember(member) && !configuring?.has(member.id) &&
    !(isLocalAgent(member) && (group.isSystem || responding));
  const rosterAction = memberRosterAction(member);
  const items: ActionItem[] = [];
  if (editable && canDetectMember(member) && !group.isSystem) {
    items.push({
      id: "detect",
      label: detecting ? "检测中" : blockedRuntime(member) ? "重新检测" : "检测",
      disabled: Boolean(detecting),
      onSelect: () => onDetect(member),
    });
  }
  const assignment = canManageMembers && adminAction(group, member);
  if (assignment) {
    items.push({
      id: "admin", label: assignment.label, disabled: adminBusy,
      onSelect: () => onAdmin(assignment.id),
    });
  }
  if (editable && onEditApiKey && acceptsMemberKey(member) && !member.systemLocked) {
    items.push({
      id: "edit-api-key",
      label: "编辑 API Key…",
      onSelect: () => {
        const value = window.prompt(
          member.kind === "chatbot" ? "粘贴新的 API Key（留空则清除）：" : "粘贴新的 API Key（留空则清除）：",
          "",
        );
        if (value !== null) onEditApiKey?.(member, value.trim());
      },
    });
  }
  if (editable && onEditApiUrl && member.kind === "chatbot" && !member.systemLocked) {
    items.push({
      id: "edit-api-url",
      label: "编辑 API 地址…",
      onSelect: () => {
        const value = window.prompt(
          "OpenAI 兼容端点，如 https://api.xxx.com/v1（留空则清除）：",
          member.apiUrl ?? "",
        );
        if (value !== null) onEditApiUrl?.(member, value.trim());
      },
    });
  }
  if (editable && !responding && !detecting && editableModel(group, member)) {
    const children: ActionItem[] = modelOptions.map((model) => ({
      id: `model:${model}`,
      label: member.model === model ? `${model} ✓` : model,
      onSelect: () => onModel(member, model),
    }));
    children.push({
      id: "model-default", label: modelName ? "使用默认模型" : "使用默认模型 ✓",
      onSelect: () => onModel(member, ""),
    }, {
      id: "model-custom",
      label: "自定义模型…",
      onSelect: () => {
        const custom = window.prompt("输入模型名称，留空使用默认模型。", modelName);
        if (custom !== null) onModel(member, custom);
      },
    });
    items.push({
      id: "models",
      label: modelName ? `切换模型 · ${modelName}` : "切换模型",
      children,
    });
  }
  if (editable && member.kind === "agent" && member.adapter === "dsh") {
    items.push({ id: "dsh", label: "跳转 DSH Web", onSelect: () => onOpenDsh?.(member) });
  }
  if (canManageMembers && member.invitePending && canInvite) {
    items.push({
      id: "revoke-invite",
      label: "撤销邀请",
      danger: true,
      onSelect: () => onRemove(member),
    });
  } else if (canManageMembers && canRemoveWorker(group, member)) {
    if (member.isActive) items.push({ id: "remove", label: "移出群", danger: true, onSelect: () => onRemove(member, false) });
    items.push({ id: "purge", label: "从名册清除", danger: true, onSelect: () => onRemove(member, true) });
  } else if (canManageMembers && member.kind === "user" && !member.invitePending && !member.systemLocked &&
      member.id !== group.ownerMemberId && !protectedAdmin(group, member)) {
    items.push({
      id: "remove",
      label: rosterAction === "delete" ? "删除" : "移除",
      danger: true,
      onSelect: () => onRemove(member),
    });
  }
  if (items.length === 0) {
    items.push({
      id: "copy-name",
      label: "复制名称",
      onSelect: () => void navigator.clipboard.writeText(member.displayName),
    });
  }
  const openMenu = (x: number, y: number) => setMenu({ x, y });
  const hold = useLongPress(openMenu);
  const dotClass = detecting || responding
    ? "busy"
    : (member.kind === "user" ? (online ? "" : "off") : member.runtimeStatus === "ready" ? "" : "off");
  const rowClass = [
    "wp-m-row",
    member.isActive ? "" : "inactive",
    member.invitePending ? "invite-pending" : "",
    responding ? "on" : "",
  ].filter(Boolean).join(" ");

  return (
    <div
      className={rowClass}
      role={onOpenDetail ? "button" : undefined}
      tabIndex={onOpenDetail ? 0 : undefined}
      onClick={onOpenDetail ? () => onOpenDetail(member) : undefined}
      onKeyDown={onOpenDetail ? (event) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); onOpenDetail(member); } } : undefined}
      onContextMenu={(event) => {
        event.preventDefault();
        openMenu(event.clientX, event.clientY);
      }}
      {...hold}
    >
      <div
        className="wp-m-av"
        style={{ background: member.avatarColor ?? "var(--lp-text-tertiary)" }}
      >
        <ProfileAvatar member={member} />
        <i className={`dot ${dotClass}`.trim()} />
      </div>
      <div className="wp-m-meta">
        <div className="wp-m-name">
          <ProfileName member={member} />
          {member.id === group.ownerMemberId && <em className="lead">群主</em>}
          {isAdmin && (
            <em className="lead">{group.groupKind === "chat" ? "默认响应" : "管理员"}</em>
          )}
          {rowAskMode && <em>Ask</em>}
          {member.kind === "chatbot" && <em>机器人</em>}
          {member.systemLocked && <em title="平台锁定的自举 Agent，不可修改/移除">系统</em>}
          {member.invitePending && <em>链接中</em>}
        </div>
        <div className="wp-m-sub">
          {member.kind === "agent" && busy ? (
            <button
              type="button"
              onClick={() => setQueueOpen((open) => !open)}
              aria-expanded={queueOpen}
              title={queueOpen ? "收起排队任务" : "展开排队任务"}
            >
              {statusText}
            </button>
          ) : (
            statusText
          )}
          {member.kind !== "user" && member.roleDescription ? ` · ${roleSummary(member.roleDescription)}` : ""}
          {member.tags ? ` · ${member.tags}` : ""}
        </div>
        {queueOpen && activeRuns.length > 0 && (
          <ul>
            {activeRuns.map((run) => (
              <li key={run.id}>
                <span>{run.status === "running" ? "执行中" : "排队中"} · {run.id.slice(0, 8)}</span>
                {canChangeRun(run) && <button type="button" onClick={() => onCancelRun(run)}>取消</button>}
              </li>
            ))}
          </ul>
        )}
      </div>
      <div className={`wp-m-state ${stateKind}`.trim()}>{stateLabel}</div>
      {menu && <ContextActionMenu items={items} x={menu.x} y={menu.y} onClose={() => setMenu(null)} />}
    </div>
  );
}
