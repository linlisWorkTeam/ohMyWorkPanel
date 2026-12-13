import { useState } from "react";
import { api } from "../api";
import { ButtonGroup, UiButton } from "../components/ui";
import type { Group, Member, TaskRun } from "../types";
import { cliLimitModes, cliLimitSession, editableCliLimits, type CliLimits, type SetCliLimits } from "./cliLimits";
import { hasActiveWork, memberConfigKey } from "./memberCli";
import { PermissionEditor, type PermissionFormProps } from "./PermissionEditor";

type Props = {
  group: Group;
  member: Member;
  runs: TaskRun[];
  isAdmin: boolean;
  busy?: boolean;
  onSetCliLimits?: SetCliLimits;
};

export function MemberCliLimits({ group, member, runs, isAdmin, busy, onSetCliLimits }: Props) {
  if (!isAdmin || !onSetCliLimits || !editableCliLimits(group, member)) return null;
  if (hasActiveWork(runs, member)) return <UiButton type="button" disabled>配置 CLI 限制</UiButton>;
  return <PermissionEditor key={memberConfigKey(member)} label="CLI 限制"
    create={() => cliLimitSession(member, api.getMemberCliLimits)} busy={busy} update={onSetCliLimits}
    form={props => <CliLimitsForm {...props} />} />;
}

export function CliLimitsForm({ initial, notice, busy, save, cancel }: PermissionFormProps<CliLimits>) {
  const [restricted, setRestricted] = useState(initial.restricted);
  const changed = restricted !== initial.restricted;
  return <form className="panel-tools" aria-label="CLI 限制"
    onSubmit={event => { event.preventDefault(); if (!busy && changed) save({ ...initial, restricted }); }}>
    {notice && <p role="alert">{notice}</p>}
    <label>
      <input type="checkbox" checked={restricted} disabled={busy}
        onChange={event => setRestricted(event.target.checked)} />
      启用原生限制
    </label>
    <p>启用后，{cliLimitModes.get(initial.adapter)}此限制与面板工具权限相互独立，不能提供完整的系统隔离。</p>
    <p>启用或解除限制会让该成员所有版本的旧会话失效。切换到支持限制的 CLI 会保留设置，切换到其他工具前需要手动解除限制。</p>
    <ButtonGroup>
      <UiButton type="button" disabled={busy} onClick={cancel}>取消</UiButton>
      <UiButton type="submit" variant="primary" disabled={busy || !changed}>保存 CLI 限制</UiButton>
    </ButtonGroup>
  </form>;
}
