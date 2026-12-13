import { useRef, useState, type FormEvent } from "react";
import { api } from "../api";
import { ButtonGroup, FormField, UiButton } from "../components/ui";
import type { Group, Member, TaskRun } from "../types";
import { clearOnly, effortInput, effortLevels, readEffort, resetEffort, supportsEffort, type Effort, type SetEffort } from "./effort";
import { editableCli, hasActiveWork, memberConfigKey } from "./memberCli";
import "./cliSwitch.css";

type Props = {
  group: Group;
  member: Member;
  runs: TaskRun[];
  isAdmin: boolean;
  busy?: boolean;
  onSetEffort?: SetEffort;
};

export function MemberEffort({ group, member, runs, isAdmin, busy, onSetEffort }: Props) {
  if (!isAdmin || !onSetEffort || !editableCli(group, member) || !supportsEffort(member.adapter)) return null;
  if (hasActiveWork(runs, member)) return <UiButton type="button" disabled>配置推理强度</UiButton>;
  return <Editor key={JSON.stringify([memberConfigKey(member), member.model])}
    member={member} busy={busy} update={onSetEffort} />;
}

function Editor({ member, busy, update }: { member: Member; busy?: boolean; update: SetEffort }) {
  const [initial, setInitial] = useState<Effort>();
  const [loading, setLoading] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState("");
  const [resetting, setResetting] = useState(false);
  const request = useRef(0);

  function cancel() {
    ++request.current;
    setInitial(undefined);
    setLoading(false);
  }

  async function edit() {
    const revision = ++request.current;
    setLoading(true);
    setError("");
    setSaved(false);
    try {
      const value = await readEffort(api, member);
      if (revision === request.current) setInitial(value);
    } catch {
      if (revision === request.current) setError("无法读取推理强度，请检查当前工具、网络和权限后重试。");
    } finally {
      if (revision === request.current) setLoading(false);
    }
  }

  async function reset() {
    if (busy || loading || resetting) return;
    setResetting(true);
    try {
      if (await resetEffort(member, question => window.confirm(question), update)) {
        setError("");
        setSaved(true);
      }
    } catch {
      setError("无法重置推理强度，请先重新读取并检查权限和任务状态。");
    } finally {
      setResetting(false);
    }
  }

  if (initial !== undefined) return <EffortForm member={member} initial={initial} busy={busy}
    cancel={cancel} save={async value => {
      await update(member, effortInput(member, value));
      setInitial(undefined);
      setSaved(true);
    }} />;

  return <div className="cli-switch">
    {loading ? <>
      <span role="status">正在读取推理强度…</span>
      <UiButton type="button" onClick={cancel}>取消</UiButton>
    </> : <UiButton type="button" disabled={busy || resetting} onClick={edit}>配置推理强度</UiButton>}
    {error && <>
      <p role="alert">{error}</p>
      <UiButton type="button" disabled={busy || resetting} onClick={reset}>重置为默认</UiButton>
    </>}
    {saved && <p role="status">推理强度已保存。</p>}
  </div>;
}

export function EffortForm({ member, initial, busy, save, cancel }: {
  member: Member;
  initial: Effort;
  busy?: boolean;
  save: (value: Effort) => Promise<void>;
  cancel: () => void;
}) {
  const resetOnly = clearOnly(member);
  const [value, setValue] = useState<Effort>(resetOnly ? null : initial);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);
  const submitting = useRef(false);
  const disabled = busy || saving;

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (disabled || submitting.current || initial === value || (resetOnly && value !== null)) return;
    submitting.current = true;
    setSaving(true);
    setFailed(false);
    try {
      await save(value);
    } catch {
      submitting.current = false;
      setSaving(false);
      setFailed(true);
    }
  }

  return <form className="cli-switch" onSubmit={submit}>
    <FormField label="推理强度" hint="可用档位取决于模型支持。不会自动切换模型或调整档位。选择默认可清除设置。">
      <select disabled={disabled} value={value ?? ""} onChange={event => {
        setValue((event.target.value || null) as Effort);
        setFailed(false);
      }}>
        <option value="">默认</option>
        {!resetOnly && Object.entries(effortLevels).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
      </select>
    </FormField>
    {resetOnly && <p role="note">
      OpenCode 需要明确的 provider/model，不能包含 # 或空白。
      {initial ? `当前已保存「${effortLevels[initial]}」，只能清除该设置。` : "请先设置模型，再选择推理强度。"}
    </p>}
    {failed && <p role="alert">无法保存推理强度，请检查当前工具、模型和任务状态后重试。</p>}
    <ButtonGroup>
      <UiButton type="button" disabled={saving} onClick={cancel}>取消</UiButton>
      <UiButton type="submit" variant="primary" disabled={disabled || value === initial}>保存推理强度</UiButton>
    </ButtonGroup>
  </form>;
}
