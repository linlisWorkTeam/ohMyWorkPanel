import { useContext, useEffect, useRef, useState, type FormEvent } from "react";
import { ButtonGroup, FormField, Modal, UiButton } from "../components/ui";
import type { AccountClient } from "./accountActions";
import { MemberProfiles } from "./MemberProfile";
import { AvatarFields, useAvatarDraft } from "./AvatarFields";
import { checkedProfile, type Profile } from "./profile";

type Props = { client: AccountClient; close: () => void; saved: () => void };

export function ProfileDialog(props: Props) {
  const [initial, setInitial] = useState<Profile>();
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let active = true;
    void props.client.profile().then(data => {
      if (active) setInitial(data);
    }).catch(() => { if (active) setFailed(true); });
    return () => { active = false; };
  }, [props.client]);
  if (initial) return <ProfileForm {...props} initial={initial} />;
  return <Modal title="编辑资料" onClose={props.close}>
    {failed ? <p role="alert">无法读取资料，请关闭后重试。</p> : <p role="status">正在读取资料…</p>}
    <UiButton type="button" onClick={props.close}>取消</UiButton>
  </Modal>;
}

export function ProfileForm({ initial, client, close, saved }: Props & { initial: Profile }) {
  const [nickname, setNickname] = useState(initial.nickname);
  const draft = useAvatarDraft(initial.avatar);
  const { avatar, preparing, invalid: invalidFile } = draft;
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const submitting = useRef(false);
  const { refresh } = useContext(MemberProfiles);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting.current || preparing || invalidFile) return;
    let profile: Profile;
    try {
      profile = checkedProfile({ nickname, avatar });
    } catch {
      setError("昵称最多 32 个字符，不能包含控制字符。");
      return;
    }
    submitting.current = true;
    setSaving(true);
    setError("");
    try {
      await client.saveProfile(profile);
      refresh();
      saved();
    } catch {
      setError("未能保存资料，请检查输入和网络后重试。");
      submitting.current = false;
      setSaving(false);
    }
  }

  const busy = preparing || saving;
  return (
    <Modal title="编辑资料" onClose={() => { if (!submitting.current) close(); }}>
      <form className="account-dialog" onSubmit={submit}>
        <FormField label="昵称" hint="最多 32 个字符，留空显示群内原名。登录名保持不变。">
          <input value={nickname} disabled={saving} onChange={event => setNickname(event.target.value)} />
        </FormField>
        <AvatarFields draft={draft} disabled={saving} onChange={() => setError("")} />
        {error && <span role="alert">{error}</span>}
        <ButtonGroup>
          <UiButton type="button" disabled={busy} onClick={() => { setNickname(""); draft.clear(); setError(""); }}>恢复默认</UiButton>
          <UiButton type="button" disabled={saving} onClick={close}>取消</UiButton>
          <UiButton type="submit" variant="primary" disabled={busy || invalidFile}>{saving ? "保存中…" : "保存资料"}</UiButton>
        </ButtonGroup>
      </form>
    </Modal>
  );
}
