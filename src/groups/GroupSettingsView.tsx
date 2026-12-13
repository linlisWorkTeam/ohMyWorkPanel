import { useEffect, useState } from "react";
import { api } from "../api";
import { GroupRulesView } from "./GroupRulesView";
import { GroupProfileSettings } from "./GroupProfileSettings";
import { CliWorkspaceHint } from "../agents/CliSession";
import { ServerPathPicker } from "./ServerPathPicker";
import type { Group, Member } from "../types";

interface Props {
  group: Group;
  members: Member[];
  isAdmin: boolean;
  onGroupPatch: (group: Group) => void;
  onMemberPatch: (member: Member) => void;
  onError: (msg: string) => void;
}

/** Group announcement + workspace settings (restored after V1.3.0 removed 项目 tab). */
export function GroupSettingsView(props: Props) {
  return <GroupSettings key={JSON.stringify([props.group.id, !!props.group.archived])}
    {...props} isAdmin={props.isAdmin && !props.group.archived} />;
}

function GroupSettings({
  group,
  members,
  isAdmin,
  onGroupPatch,
  onMemberPatch,
  onError,
}: Props) {
  const [groupWs, setGroupWs] = useState(group.workspacePath);
  const [savingWs, setSavingWs] = useState(false);
  const [editingAgent, setEditingAgent] = useState<string | null>(null);
  const [agentWs, setAgentWs] = useState("");

  useEffect(() => {
    setGroupWs(group.workspacePath);
  }, [group.id, group.workspacePath]);

  const agents = members.filter((m) => m.kind === "agent" && m.isActive);

  const saveGroupWorkspace = async () => {
    if (!isAdmin) return;
    setSavingWs(true);
    try {
      const g = await api.updateGroupWorkspace(group.id, groupWs);
      onGroupPatch({ ...group, ...g });
    } catch (e: unknown) {
      onError(e instanceof Error ? e.message : String(e));
    } finally {
      setSavingWs(false);
    }
  };

  const saveAgentWorkspace = async (memberId: string) => {
    if (!isAdmin) return;
    try {
      const m = await api.updateMemberWorkspace(memberId, agentWs);
      onMemberPatch(m);
      setEditingAgent(null);
    } catch (e: unknown) {
      onError(e instanceof Error ? e.message : String(e));
    }
  };

  const isChat = group.groupKind === "chat";

  return (
    <div className="project-workflow group-settings-view">
      <GroupProfileSettings key={group.id} group={group} />
      <section className="wf-section">
        <h2>{group.groupKind === "chat" ? "群公告" : "项目群规则"}</h2>
        <GroupRulesView key={group.id} group={group} members={members}
          onSaved={(_, announcement) => onGroupPatch({ ...group, announcement })} />
      </section>

      {isAdmin && !isChat && (
        <section className="wf-section">
          <h2>群工作目录</h2>
          <p className="wf-hint">Agent 默认在此服务器绝对路径下执行；须为已存在目录。</p>
          <CliWorkspaceHint scope="group" />
          <div className="wf-workspace">
            <p className="wf-meta">当前：<code>{group.workspacePath || "（未设置）"}</code></p>
            <div className="wf-ws-edit">
              <ServerPathPicker value={groupWs} onChange={setGroupWs} onError={onError} />
              <button
                className="pm-btn sm"
                disabled={savingWs || groupWs === group.workspacePath}
                onClick={() => void saveGroupWorkspace()}
              >
                {savingWs ? "保存中…" : "更新群工作区"}
              </button>
            </div>
          </div>
        </section>
      )}

      {isAdmin && !isChat && (
        <section className="wf-section">
          <h2>Agent 工作区</h2>
          <CliWorkspaceHint scope="member" />
          <p className="wf-hint">可覆盖单个 Agent 的沙箱路径（须落在群工作区下；支持相对路径，如 <code>agents/a1</code>）。</p>
          <div className="agent-lanes">
            {agents.map((agent) => (
              <div key={agent.id} className="agent-lane">
                <div className="lane-head">
                  <span className="lane-dot" style={{ background: agent.avatarColor }} />
                  <strong>{agent.displayName}</strong>
                  <small>{agent.adapter ?? "—"}</small>
                </div>
                <div className="lane-ws">
                  <code title={agent.workspacePath ?? ""}>{agent.workspacePath ?? "（默认沙箱）"}</code>
                  {editingAgent === agent.id ? (
                    <div className="wf-ws-edit">
                      <ServerPathPicker value={agentWs} onChange={setAgentWs} onError={onError} allowRelative />
                      <button className="pm-btn sm" onClick={() => void saveAgentWorkspace(agent.id)}>保存</button>
                      <button className="pm-btn sm quiet" onClick={() => setEditingAgent(null)}>取消</button>
                    </div>
                  ) : (
                    <button
                      className="pm-btn sm quiet"
                      onClick={() => {
                        setEditingAgent(agent.id);
                        setAgentWs(agent.workspacePath || group.workspacePath);
                      }}
                    >
                      改工作区
                    </button>
                  )}
                </div>
              </div>
            ))}
            {agents.length === 0 && <p className="wf-hint">暂无 Agent</p>}
          </div>
        </section>
      )}
    </div>
  );
}
