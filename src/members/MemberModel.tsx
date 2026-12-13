import { useId, useRef, useState, type FormEvent } from "react";
import { ButtonGroup, FormField, UiButton } from "../components/ui";
import type { Group, Member, TaskRun } from "../types";
import { hasActiveWork, memberConfigKey } from "./memberCli";
import { displayedModel, editableModel, modelSuggestions, sameModelSource, type ChangeModel } from "./modelChoice";
import "./cliSwitch.css";

export function ModelField({ adapter, value, disabled, onChange }: {
  adapter: Member["adapter"]; value: string; disabled?: boolean; onChange: (value: string) => void;
}) {
  const id = useId();
  const options = modelSuggestions(adapter);
  return <div className="member-model-field">
    <FormField label="模型名称" hint="可直接输入或从候选中选择。留空或填写 default 使用默认模型，实际可用性取决于服务商。">
      <input list={id} value={value} disabled={disabled} autoComplete="off" spellCheck={false}
        placeholder="使用默认模型" onChange={event => onChange(event.target.value)} />
    </FormField>
    <datalist id={id}>{options.map(model => <option key={model} value={model} />)}</datalist>
  </div>;
}

type Props = {
  group: Group;
  member: Member;
  runs: TaskRun[];
  isAdmin: boolean;
  busy?: boolean;
  onModel?: ChangeModel;
};

export function MemberModel({ group, member, runs, isAdmin, busy, onModel }: Props) {
  if (!isAdmin || !onModel || !editableModel(group, member)) return null;
  if (hasActiveWork(runs, member)) return <UiButton type="button" disabled>配置模型</UiButton>;
  return <Editor key={memberConfigKey(member)} member={member} busy={busy} update={onModel} />;
}

function Editor({ member, busy, update }: { member: Member; busy?: boolean; update: ChangeModel }) {
  const [editing, setEditing] = useState(false);
  const [saved, setSaved] = useState<string>();
  if (editing) return <ModelForm member={member} busy={busy} cancel={() => setEditing(false)} save={async (source, value) => {
    await update(source, value);
    setSaved(displayedModel(value));
    setEditing(false);
  }} />;
  return <div className="cli-switch">
    <UiButton type="button" disabled={busy} onClick={() => { setSaved(undefined); setEditing(true); }}>配置模型</UiButton>
    {saved === displayedModel(member.model) && <p role="status">模型已保存。</p>}
  </div>;
}

export function ModelForm({ member, busy, save, cancel }: {
  member: Member; busy?: boolean; save: ChangeModel; cancel: () => void;
}) {
  const [source] = useState(member);
  const [value, setValue] = useState(() => displayedModel(source.model));
  const [error, setError] = useState("");
  const submitting = useRef(false);
  const [saving, setSaving] = useState(false);
  const stale = !sameModelSource(member, source);
  const disabled = stale || busy || saving;
  const unchanged = displayedModel(value) === displayedModel(source.model);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (disabled || unchanged || submitting.current) return;
    submitting.current = true;
    setSaving(true);
    setError("");
    try {
      await save(source, value);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
      submitting.current = false;
      setSaving(false);
    }
  }

  return <form className="cli-switch" aria-label="成员模型" onSubmit={submit}>
    <ModelField adapter={source.adapter} value={value} disabled={disabled}
      onChange={text => { setError(""); setValue(text); }} />
    {(stale || error) && <p role="alert">{stale ? "成员的模型已变更，请取消后重新配置。" : error}</p>}
    <ButtonGroup>
      <UiButton type="button" disabled={saving} onClick={cancel}>取消</UiButton>
      <UiButton type="submit" variant="primary" disabled={disabled || unchanged}>保存模型</UiButton>
    </ButtonGroup>
  </form>;
}
