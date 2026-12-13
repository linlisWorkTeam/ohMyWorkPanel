import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { ButtonGroup, UiButton } from "../components/ui";
import type { Group, Member, TaskRun } from "../types";
import { hasActiveWork, memberConfigKey } from "./memberCli";
import { editablePanelTools, panelToolLabels, panelToolSession, type PanelTools, type SetPanelTools } from "./panelTools";
import "./panelTools.css";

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
  return <Editor key={memberConfigKey(member)} member={member} busy={busy} update={onSetPanelTools} />;
}

function Editor({ member, busy, update }: { member: Member; busy?: boolean; update: SetPanelTools }) {
  const [session] = useState(() => panelToolSession(member, api.getMemberPanelTools));
  const [initial, setInitial] = useState<PanelTools>();
  const [loading, setLoading] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState("");
  const submitting = useRef(false);
  useEffect(() => session.cancel, [session]);

  async function edit(conflict = false) {
    setSaved(false);
    setError("");
    setLoading(true);
    try {
      const data = await session.open();
      if (!data) return;
      if (conflict) setError("权限已被其他窗口更改。已读取最新权限，请重新选择并确认。");
      setInitial(data);
    } catch {
      setError("无法读取完整的面板工具权限，请检查权限和网络后重试。");
    }
    setLoading(false);
  }

  function cancel() {
    setError("");
    session.cancel();
    setInitial(undefined);
    setLoading(false);
  }

  async function save(value: PanelTools) {
    if (busy || submitting.current) return;
    submitting.current = true;
    try {
      const result = await session.save(value, update);
      if (!result) return;
      if (result === "conflict") {
        setInitial(undefined);
        await edit(true);
        return;
      }
      setSaved(true);
    } catch {
      setError("无法确认保存结果，请重新读取面板工具权限。");
    } finally {
      submitting.current = false;
    }
    setInitial(undefined);
  }

  if (initial) return <PanelToolsForm member={member} initial={initial} notice={error} busy={busy} save={save} cancel={cancel} />;
  return <div className="panel-tools">
    {loading ? <>
      <span role="status">正在读取面板工具权限…</span>
      <UiButton type="button" onClick={cancel}>取消</UiButton>
    </> : <UiButton type="button" disabled={busy} onClick={() => void edit()}>配置面板工具</UiButton>}
    {error && <p role="alert">{error}</p>}
    {saved && <p role="status">面板工具权限已保存。</p>}
  </div>;
}

export function PanelToolsForm({ member, initial, busy, save, cancel, notice }: {
  member: Member;
  initial: PanelTools;
  notice?: string;
  busy?: boolean;
  save: (value: PanelTools) => void;
  cancel: () => void;
}) {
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
