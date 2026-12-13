import { createContext, useContext, useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react";
import { AvatarFields, useAvatarDraft } from "../accounts/AvatarFields";
import { ButtonGroup, FormField, UiButton } from "../components/ui";
import type { Group } from "../types";
import { checkedGroupInput, createDirectory, type GroupIdentity, type GroupProfile, type GroupProfileClient, type Profiles } from "./groupProfiles";
import type { RefreshWorkspace } from "./workspaceSwitch";
import { canDeleteProject } from "./groupDeletion";
import { ProjectDeletion } from "./ProjectDeletion";
import "./groupProfile.css";

type Directory = Pick<ReturnType<typeof createDirectory>, "reload" | "save"> & {
  profiles: Profiles;
  onDeleted?: (groupId: string) => void;
  refreshWorkspace?: RefreshWorkspace;
};
export const GroupDirectory = createContext<Directory | null>(null);

export function useGroupDirectory(client: GroupProfileClient, enabled: boolean, groups: Group[]): Directory {
  const [profiles, publish] = useState<Profiles>(new Map());
  const source = useMemo(() => createDirectory(client, publish), [client]);
  const scope = useMemo(() => JSON.stringify(groups.map(g => [g.id, !!g.archived]).sort()), [groups]);
  useEffect(() => () => source.clear(), [source]);
  useEffect(() => {
    if (enabled && groups.length) void source.reload();
    else {
      source.clear();
      publish(new Map());
    }
  }, [enabled, source, scope, groups.length]);
  return useMemo(() => ({ ...source, profiles }), [source, profiles]);
}

export function GroupAvatar({ group, fallback }: { group: Group; fallback?: ReactNode }) {
  const profile = useContext(GroupDirectory)?.profiles.get(group.id);
  if (profile?.avatar) return <img className="group-profile-avatar" src={profile.avatar} alt="" />;
  return fallback ?? Array.from(profile?.name || group.name)[0];
}

export function GroupProfileSettings({ group }: { group: Group }) {
  const directory = useContext(GroupDirectory);
  const profile = directory?.profiles.get(group.id);
  const [editing, setEditing] = useState(false);
  const [saved, setSaved] = useState(false);
  const editable = !!profile?.canEdit && !group.archived && !group.isSystem;
  useEffect(() => {
    if (!editable) setEditing(false);
  }, [editable]);
  if (!directory) return null;

  return (
    <section className="group-profile" aria-label="群资料">
      <div className="group-profile-line">
        <span className="group-profile-icon"><GroupAvatar group={group} /></span>
        <strong>{profile?.name ?? group.name}</strong>
        {!profile && <UiButton type="button" onClick={() => void directory.reload()}>刷新群资料</UiButton>}
        {editable && !editing && <UiButton type="button" onClick={() => { setEditing(true); setSaved(false); }}>编辑群资料</UiButton>}
      </div>
      {saved && <p role="status">群资料已保存。</p>}
      {!editing && directory.onDeleted && canDeleteProject(group, profile) &&
        <ProjectDeletion key={JSON.stringify([group.id, group.name, group.workspacePath, !!group.archived])}
          group={group} onDeleted={directory.onDeleted} />}
      {editing && editable && profile && <GroupProfileForm initial={profile} cancel={() => setEditing(false)}
        save={async input => {
          await directory.save(group.id, input);
          setEditing(false);
          setSaved(true);
        }} />}
    </section>
  );
}

export function GroupProfileForm({ initial, save, cancel }: {
  initial: GroupProfile; save: (input: GroupIdentity) => Promise<void>; cancel: () => void;
}) {
  const [name, setName] = useState(initial.name);
  const draft = useAvatarDraft(initial.avatar);
  const [error, setError] = useState("");
  const submitting = useRef(false);
  const [saving, setSaving] = useState(false);
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting.current || draft.preparing || draft.invalid) return;
    let input: GroupIdentity;
    try {
      input = checkedGroupInput({ name, avatar: draft.avatar });
    } catch {
      setError("群名称需为 1～64 个字符，不能包含控制字符。");
      return;
    }
    submitting.current = true;
    setSaving(true);
    setError("");
    try {
      await save(input);
    } catch {
      setError("无法保存群资料，请检查权限和网络后重试。");
      submitting.current = false;
      setSaving(false);
    }
  }

  return <form className="account-dialog" onSubmit={submit}>
    <FormField label="群名称" hint="1～64 个字符，可与其他群同名。">
      <input value={name} required disabled={saving} onChange={event => setName(event.target.value)} />
    </FormField>
    <AvatarFields group draft={draft} disabled={saving} onChange={() => setError("")} />
    {error && <span role="alert">{error}</span>}
    <ButtonGroup>
      <UiButton type="button" disabled={saving} onClick={cancel}>取消</UiButton>
      <UiButton type="submit" variant="primary" disabled={saving || draft.preparing || draft.invalid}>
        {saving ? "保存中…" : "保存群资料"}
      </UiButton>
    </ButtonGroup>
  </form>;
}
