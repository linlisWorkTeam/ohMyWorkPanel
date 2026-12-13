import { useState } from "react";
import { api } from "../api";
import { ButtonGroup, UiButton } from "../components/ui";
import type { Group, Member, TaskRun } from "../types";
import { hasActiveWork, memberConfigKey } from "./memberCli";
import { editablePanelTools, panelToolLabels, panelToolSession, type PanelTools, type SetPanelTools } from "./panelTools";
import { PermissionEditor, type PermissionFormProps } from "./PermissionEditor";

type Props = {
  group: Group;
  member: Member;
  runs: TaskRun[];
  isAdmin: boolean;
  busy?: boolean;
  onSetPanelTools?: SetPanelTools;
};

export function MemberPanelTools({ group, member, runs, isAdmin, busy, onSetPanelTools }: Props) {
  if (!isAdmin || !onSetPanelTools || !editablePanelTools(group, member)) return null;
  if (hasActiveWork(runs, member)) return <UiButton type="button" disabled>配置面板工具</UiButton>;
  return <PermissionEditor key={memberConfigKey(member)} label="面板工具权限"
    create={() => panelToolSession(member, api.getMemberPanelTools)} busy={busy} update={onSetPanelTools}
    form={props => <PanelToolsForm member={member} {...props} />} />;
}

export function PanelToolsForm({ member, initial, busy, save, cancel, notice }: PermissionFormProps<PanelTools> & { member: Member }) {
  const chatbot = member.kind === "chatbot";
  const [draft, setDraft] = useState(() => chatbot ? { ...initial, gitActions: false } : initial);
  const fields = Object.keys(panelToolLabels) as (keyof PanelTools)[];
  const changed = fields.some(key => draft[key] !== initial[key]);
  return <form className="panel-tools" aria-label="面板工具权限"
    onSubmit={event => { event.preventDefault(); if (!busy && changed) save(draft); }}>
    {notice && <p role="alert">{notice}</p>}
    <p>仅限制面板提供的工具。启用后仍受群规则和审批约束，不能替代本机 CLI 的安全设置。切换 CLI 后保留这些限制。</p>
    {fields.map(key => (
      <label key={key}>
        <input type="checkbox" checked={draft[key]} disabled={busy || (chatbot && key === "gitActions")}
          onChange={event => setDraft({ ...draft, [key]: event.target.checked })} />
        {panelToolLabels[key]}
      </label>
    ))}
    {chatbot && <small>ChatBot 不支持面板 Git 操作。</small>}
    <ButtonGroup>
      <UiButton type="button" disabled={busy} onClick={cancel}>取消</UiButton>
      <UiButton type="submit" variant="primary" disabled={busy || !changed}>保存面板工具权限</UiButton>
    </ButtonGroup>
  </form>;
}
