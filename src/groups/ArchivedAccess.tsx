import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api } from "../api";
import { Modal, UiButton } from "../components/ui";
import type { Group, Member } from "../types";

type Access = { group: Group; viewerId: string; web: boolean; members: Member[] };

function revocation({ group, viewerId, web }: Access, member: Member) {
  if (!group.archived || group.isSystem || group.id !== member.groupId || member.kind !== "user"
    || member.id === group.ownerMemberId || member.systemLocked || member.authUserId === viewerId) return;
  if (member.invitePending) return web && !member.authUserId ? "revoke" : undefined;
  if (member.isActive && member.authUserId) return "remove";
}

export function ArchivedAccess(props: Access & {
  isAdmin: boolean; refresh: (groupId: string) => Promise<void>;
}) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const submitting = useRef(false);
  if (!props.isAdmin || !props.viewerId || !props.group.archived || props.group.isSystem) return null;
  if (!props.web && !open && !props.members.some(member => revocation(props, member))) return null;
  const title = props.web ? "管理邀请" : "管理成员";

  async function withdraw(member: Member, action: "revoke" | "remove") {
    if (submitting.current || revocation(props, member) !== action) return;
    const message = action === "revoke" ? `撤销 ${member.displayName} 的邀请？链接和邀请码都将失效。`
      : `将 ${member.displayName} 移出群？将撤销该成员的访问权限，保留历史消息和运行记录。`;
    if (!window.confirm(message)) return;
    submitting.current = true;
    setBusy(true);
    setError("");
    try {
      try {
        if (action === "revoke") await api.revokeInvite(props.group.id, member.id);
        else await api.removeMember(props.group.id, member.id);
      } finally {
        await props.refresh(props.group.id);
      }
    } catch {
      setError("无法确认撤权结果，请刷新后重试。");
    } finally {
      submitting.current = false;
      setBusy(false);
    }
  }

  return <>
    <UiButton className="invitation-open" type="button" onClick={() => { setOpen(true); setError(""); }}>{title}</UiButton>
    {open && createPortal(
      <Modal title={title} onClose={() => { if (!submitting.current) setOpen(false); }}>
        <div className="invitation-manager">
          <p>本群已归档。可撤销访问权限，历史记录会保留。</p>
          {error && <p role="alert">{error}</p>}
          <ArchivedMemberList {...props} busy={busy}
            onRevoke={member => void withdraw(member, "revoke")} onRemove={member => void withdraw(member, "remove")} />
        </div>
      </Modal>, document.body,
    )}
  </>;
}

export function ArchivedMemberList(props: Access & {
  busy: boolean; onRevoke: (member: Member) => void; onRemove: (member: Member) => void;
}) {
  const targets = props.members.filter(member => revocation(props, member));
  if (!targets.length) return <p role="status">没有可撤销的访问权限。</p>;
  return <>{targets.map(member => (
    <article key={member.id} className="pending-invite" aria-label={member.displayName}>
      <span>{member.displayName}</span>
      <UiButton type="button" variant="danger" disabled={props.busy}
        onClick={() => member.invitePending ? props.onRevoke(member) : props.onRemove(member)}>
        {member.invitePending ? "撤销邀请" : "移出群"}
      </UiButton>
    </article>
  ))}</>;
}
