import { useContext, useEffect, useRef, useState, type FormEvent } from "react";
import { api } from "../api";
import { AvatarFields, useAvatarDraft } from "../accounts/AvatarFields";
import { MemberProfiles } from "../accounts/MemberProfile";
import { ButtonGroup, FormField, UiButton } from "../components/ui";
import type { Group, Member, TaskRun } from "../types";
import { availableMember } from "./memberForm";
import { checkedWorkerProfile, type WorkerProfile } from "./workerProfile";
import "./workerProfile.css";

type Props = {
  group: Group;
  member: Member;
  runs: TaskRun[];
  isAdmin: boolean;
  onRefresh?: () => void | Promise<void>;
};

export function WorkerProfileEditor({ group, member, runs, isAdmin, onRefresh }: Props) {
  if (!isAdmin || group.archived || group.isSystem || member.groupId !== group.id ||
      !availableMember(member) || member.systemLocked || member.invitePending ||
      (member.kind !== "agent" && member.kind !== "chatbot")) return null;
  if (runs.some(run => run.agentMemberId === member.id && run.status === "running")) {
    return <p className="member-detail-hint">正在执行任务，结束后可编辑资料。</p>;
  }
  // Dispose of all private form state on a change of membership, authority or availability.
  return <Editor key={JSON.stringify([group.id, member.id])} groupId={group.id} memberId={member.id} onRefresh={onRefresh} />;
}

function Editor({ groupId, memberId, onRefresh }: {
  groupId: string;
  memberId: string;
  onRefresh: Props["onRefresh"];
}) {
  const [initial, setInitial] = useState<WorkerProfile>();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  const generation = useRef(0);
  const { publishAvatar } = useContext(MemberProfiles);
  const latest = useRef(publishAvatar);
  useEffect(() => { latest.current = publishAvatar; }, [publishAvatar]);
  useEffect(() => () => { ++generation.current; }, []);

  function cancel() {
    ++generation.current;
    setInitial(undefined);
    setLoading(false);
    setError("");
  }

  async function edit() {
    const request = ++generation.current;
    setSaved(false);
    setError("");
    setLoading(true);
    try {
      const data = await api.getWorkerProfile(groupId, memberId);
      if (request === generation.current) setInitial(data);
    } catch {
      if (request === generation.current) setError("无法读取成员资料，请检查权限或网络后重试。");
    } finally {
      if (request === generation.current) setLoading(false);
    }
  }

  async function save(input: WorkerProfile) {
    const request = generation.current;
    const data = await api.updateWorkerProfile(groupId, memberId, input);
    if (request !== generation.current) return;
    setInitial(undefined);
    setSaved(true);
    // A group event may already have started a newer public directory request.
    if (latest.current === publishAvatar) publishAvatar?.(memberId, data.avatar);
    try {
      await onRefresh?.();
    } catch {
      if (request === generation.current) setError("已保存，请刷新群信息查看最新资料。");
    }
  }

  if (initial) return <WorkerProfileForm initial={initial} cancel={cancel} save={save} />;
  return <div className="worker-profile">
    {loading ? <>
      <span role="status">正在读取成员资料…</span>
      <UiButton type="button" onClick={cancel}>取消</UiButton>
    </> : <UiButton type="button" onClick={edit}>编辑成员资料</UiButton>}
    {saved && !error && <p role="status">成员资料已保存。</p>}
    {error && <p role="alert">{error}</p>}
  </div>;
}

export function WorkerProfileForm({ initial, cancel, save }: {
  initial: WorkerProfile;
  cancel: () => void;
  save: (input: WorkerProfile) => Promise<void>;
}) {
  const [displayName, setName] = useState(initial.displayName);
  const [roleDescription, setRole] = useState(initial.roleDescription);
  const [systemPrompt, setPrompt] = useState(initial.systemPrompt);
  const draft = useAvatarDraft(initial.avatar);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const submitting = useRef(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting.current || draft.invalid || draft.preparing) return;
    let input: WorkerProfile;
    try {
      input = checkedWorkerProfile({ displayName, roleDescription, systemPrompt, avatar: draft.avatar });
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "请检查成员资料。");
      return;
    }
    submitting.current = true;
    setSaving(true);
    setError("");
    try {
      await save(input);
    } catch {
      setError("无法保存，请检查是否重名、成员是否空闲以及当前权限。");
      submitting.current = false;
      setSaving(false);
    }
  }

  return <form className="account-dialog worker-profile" aria-label="执行成员资料" autoComplete="off" onSubmit={submit}>
    <FormField label="成员名称" hint="1～64 个字符，不能与群内活跃成员重名。">
      <input value={displayName} required disabled={saving} onChange={event => setName(event.target.value)} />
    </FormField>
    <FormField label="角色说明" hint="群成员可见，最多 4000 个字符。">
      <textarea value={roleDescription} rows={3} disabled={saving} onChange={event => setRole(event.target.value)} />
    </FormField>
    <FormField label="专属系统提示" hint="仅平台管理员可查看和编辑。提示将发送给模型，请勿填写密钥。最多 8000 个字符。">
      <textarea value={systemPrompt} rows={5} disabled={saving} spellCheck={false} autoComplete="off"
        onChange={event => setPrompt(event.target.value)} />
    </FormField>
    <AvatarFields draft={draft} disabled={saving} onChange={() => setError("")} />
    {error && <p role="alert">{error}</p>}
    <ButtonGroup>
      <UiButton type="button" disabled={saving} onClick={cancel}>取消</UiButton>
      <UiButton type="submit" variant="primary" disabled={saving || draft.invalid || draft.preparing}>
        {saving ? "保存中…" : "保存成员资料"}
      </UiButton>
    </ButtonGroup>
  </form>;
}
