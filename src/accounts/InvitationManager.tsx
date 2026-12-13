import { useEffect, useState, type FormEvent } from "react";
import { createPortal } from "react-dom";
import { api } from "../api";
import { ButtonGroup, FormField, Modal, UiButton } from "../components/ui";
import type { AddMemberResult, Member } from "../types";
import { inviteLifetime } from "./invitations";

export type InvitationWindow = { groupId: string; created?: AddMemberResult };

interface Props {
  info: InvitationWindow;
  members: Member[];
  close: () => void;
  refresh: (groupId: string) => Promise<void>;
  revoke: (member: Member) => Promise<void>;
}

function InvitationInfo({ created }: { created: AddMemberResult }) {
  const [notice, setNotice] = useState("");
  const values = [
    ["邀请链接", window.location.origin + created.inviteUrl],
    ["邀请码", created.inviteToken],
  ] as const;
  async function copy(label: string, value: string) {
    try {
      await navigator.clipboard.writeText(value);
      setNotice(label + "已复制。");
    } catch {
      setNotice("浏览器无法复制，请选中对应内容手动复制。");
    }
  }
  return (
    <section aria-label="邀请信息">
      <p>{created.displayName} · {inviteLifetime(created.inviteExpiresAt ?? 0)}。请在关闭前保存。</p>
      {values.map(([label, value]) => value && (
        <div className="invite-share" key={label}>
          <FormField label={label}>
            <input readOnly value={value} onFocus={event => event.target.select()} />
          </FormField>
          <UiButton onClick={() => void copy(label, value)}>复制{label}</UiButton>
        </div>
      ))}
      <span role="status">{notice}</span>
    </section>
  );
}

export function InvitationManager({ info, members, close, refresh, revoke }: Props) {
  const { groupId } = info;
  const [latest, setLatest] = useState(info.created);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [link, setLink] = useState(false);
  const [users, setUsers] = useState<{ id: string; username: string }[]>([]);
  const [notice, setNotice] = useState("");
  const pending = members.filter(member => member.invitePending && member.groupId === groupId);
  useEffect(() => {
    if (!link) return;
    let active = true;
    void api.listJoinableUsers(groupId).then(
      result => { if (active) setUsers(result); },
      () => { if (active) setError("无法读取可加入的账号。"); },
    );
    return () => { active = false; };
  }, [groupId, link]);

  async function run(action: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await action();
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "操作失败，请重试。");
    } finally { setBusy(false); }
  }
  function add(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(form);
    const displayName = String(data.get("displayName")).trim();
    if (!displayName) return setError("请填写显示名称。");
    void run(async () => {
      const created = await api.addMember({
        groupId, displayName, kind: "user", roleDescription: "",
        ...(link ? { existingAuthUserId: String(data.get("account")) } : { invite: true }),
      });
      form.reset();
      if (link) {
        setNotice("已加入已有账号。");
        setLink(false);
      } else {
        setLatest(created);
      }
      await refresh(groupId);
    });
  }

  return createPortal(
    <Modal title="管理邀请" onClose={() => { if (!busy) close(); }}>
      <div className="invitation-manager">
        <form onSubmit={add}>
          <FormField label="显示名称">
            <input name="displayName" required disabled={busy} autoComplete="off" />
          </FormField>
          {link && (
            <FormField label="已有账号">
              <select name="account" required disabled={busy}>
                <option value="">选择已有账号</option>
                {users.map(user => <option key={user.id} value={user.id}>{user.username}</option>)}
              </select>
            </FormField>
          )}
          <ButtonGroup>
            <UiButton type="button" disabled={busy} onClick={() => { setError(""); setLink(!link); }}>
              {link ? "改用邀请链接" : "关联已有账号"}
            </UiButton>
            <UiButton type="submit" variant="primary" disabled={busy}>
              {link ? "确认加入" : "生成邀请"}
            </UiButton>
          </ButtonGroup>
        </form>
        {error && <p role="alert">{error}</p>}
        {notice && <p role="status">{notice}</p>}
        {latest?.inviteToken && latest.inviteUrl && pending.some(m => m.id === latest.id) && (
          <InvitationInfo key={latest.id} created={latest} />
        )}
        <strong>待接受邀请 · {pending.length}</strong>
        {pending.map(member => (
          <div key={member.id} className="pending-invite">
            <span>{member.displayName}</span>
            <UiButton variant="danger" disabled={busy} onClick={() => void run(() => revoke(member))}>撤销邀请</UiButton>
          </div>
        ))}
      </div>
    </Modal>, document.body,
  );
}
