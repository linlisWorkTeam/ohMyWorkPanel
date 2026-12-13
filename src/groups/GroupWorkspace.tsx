import { useContext, useRef, useState } from "react";
import { api, requiresAuth } from "../api";
import { CliWorkspaceHint } from "../agents/CliSession";
import { FormField, UiButton } from "../components/ui";
import type { Group, Member, TaskRun } from "../types";
import { GroupDirectory } from "./GroupProfileSettings";
import { ServerPathPicker } from "./ServerPathPicker";
import { switchableProject, switchWorkspace, type RefreshWorkspace } from "./workspaceSwitch";
import "./groupWorkspace.css";

type Props = {
  group: Group;
  isAdmin: boolean;
  members: Member[];
  runs?: TaskRun[];
  hasAgentEditor?: boolean;
  onGroupPatch?: (group: Group) => void;
  onMemberPatch?: (member: Member) => void;
};

export function GroupWorkspace(props: Props) {
  const { group, isAdmin } = props;
  const directory = useContext(GroupDirectory);
  const profile = directory?.profiles.get(group.id);
  const manager = profile?.groupId === group.id && profile.canManage === true;
  if (!switchableProject(group) || (!isAdmin && !manager)) return null;
  // Older project workflow hosts receive patches rather than the shared refresh callback.
  const refresh = directory?.refreshWorkspace ?? (async (id: string) => {
    if (!props.onGroupPatch || !props.onMemberPatch) throw new Error();
    const state = await api.getGroupState(id);
    if (state.group.id !== id) throw new Error();
    props.onGroupPatch(state.group);
    for (const member of state.members) {
      if (member.groupId === id) props.onMemberPatch(member);
    }
  });
  return <WorkspacePanel key={JSON.stringify([group.id, isAdmin])} {...props} refresh={refresh} />;
}

function WorkspacePanel({ group, members, runs, isAdmin, refresh, hasAgentEditor }: Props & { refresh: RefreshWorkspace }) {
  const [busy, setBusy] = useState(false);
  const [reload, setReload] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const submitting = useRef(false);
  const running = runs?.some(run => run.groupId === group.id && run.status === "running");
  const agents = members.filter(m => m.groupId === group.id && m.kind === "agent" && m.isActive);

  async function submit(next?: string) {
    if (submitting.current || (next && running)) return;
    submitting.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      if (next === undefined) {
        await refresh(group.id);
        setReload(false);
        setNotice("工作目录已刷新。");
        return;
      }
      const result = await switchWorkspace(api.updateGroupWorkspace, group, next, refresh);
      if (result === "refresh-needed") {
        setReload(true);
        setError("目录已保存，未能刷新成员路径。请刷新目录。");
      } else {
        setNotice(result === "unchanged" ? "仍为原目录，CLI 会话未变化。" : "群工作目录已更新。");
      }
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      submitting.current = false;
      setBusy(false);
    }
  }

  return <section className="group-workspace" aria-label="群工作目录">
    <h3>群工作目录</h3>
    <p>当前目录 <code>{group.workspacePath || "未设置"}</code></p>
    <p>切换后保留项目历史、记忆和每位 Agent 的相对路径，不移动文件。下次执行时重建本群所有成员的 CLI 会话。任务运行或 Git 写入期间不能切换。</p>
    {requiresAuth && <p>使用服务器 CLI 时，请让主机管理员核对新目录的 Runner 授权，并预先建好成员子目录。切换不会修改主机授权。</p>}
    <CliWorkspaceHint scope="group" />
    {running && <p role="status">有任务正在运行，请等任务结束后再切换。</p>}
    {error && <p role="alert">{error}</p>}
    {notice && <p role="status">{notice}</p>}
    {reload ? <UiButton type="button" disabled={busy} onClick={() => void submit()}>刷新目录</UiButton> :
      <WorkspacePicker key={group.workspacePath} path={group.workspacePath} isAdmin={isAdmin}
        disabled={busy || !!running} clear={() => { setError(""); setNotice(""); }}
        fail={setError} submit={next => void submit(next)} />}
    {!hasAgentEditor && agents.length > 0 && <dl aria-label="Agent 工作目录">
      {agents.map(member => <div key={member.id}>
        <dt>{member.displayName}</dt>
        <dd><code>{member.workspacePath || "默认沙箱"}</code></dd>
      </div>)}
    </dl>}
  </section>;
}

function WorkspacePicker({ path, isAdmin, disabled, clear, fail, submit }: {
  path: string; isAdmin: boolean; disabled: boolean; clear: () => void; fail: (error: string) => void;
  submit: (next: string) => void;
}) {
  const [next, setNext] = useState(path);
  const select = (value: string) => { clear(); setNext(value); };

  return <fieldset disabled={disabled}>
    {isAdmin ?
      <ServerPathPicker value={next} onBrowse={() => setNext("")} onChange={select} onError={fail} /> :
      <FormField label="工作目录绝对路径" hint={requiresAuth ? "请输入服务器上已有的目录。" : "请输入本机已有的目录。"}>
        <input autoComplete="off" value={next} onChange={event => select(event.target.value)} />
      </FormField>}
    <UiButton type="button" disabled={disabled || !next.trim() || next.trim() === path}
      onClick={() => submit(next)}>更新群工作区</UiButton>
  </fieldset>;
}
