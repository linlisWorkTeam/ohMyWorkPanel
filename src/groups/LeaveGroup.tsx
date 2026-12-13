import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { AccountClient } from "../accounts/accountActions";
import { ButtonGroup, Modal, UiButton } from "../components/ui";
import type { Group, Member } from "../types";
import { leaveGroup } from "./departure";
import "./leaveGroup.css";

export function LeaveGroup({ group, members, viewerId, client, isAdmin, reset }: {
  group: Group; members: Member[]; viewerId?: string; client: AccountClient | null;
  isAdmin: boolean; reset?: () => void;
}) {
  const [open, setOpen] = useState(false);
  if (!client || !viewerId || !reset || group.isSystem) return null;
  // The chat sender can be an administrator fallback. Departure needs an actual membership.
  const mine = members.find(member => member.groupId === group.id && member.kind === "user"
    && member.isActive && !member.invitePending && member.authUserId === viewerId);
  if (!mine || mine.id === group.ownerMemberId) return null;

  return (
    <div className="leave-group">
      <UiButton type="button" onClick={() => setOpen(true)}>退出本群</UiButton>
      {open && createPortal(
        <LeaveDialog group={group} isAdmin={isAdmin} close={() => setOpen(false)}
          confirm={() => leaveGroup(client, group.id, viewerId, reset)} />, document.body,
      )}
    </div>
  );
}

export function LeaveDialog({ group, isAdmin, close, confirm }: {
  group: Group; isAdmin: boolean; close: () => void; confirm: () => Promise<void>;
}) {
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const submitting = useRef(false);
  async function submit() {
    if (submitting.current) return;
    submitting.current = true;
    setBusy(true);
    setFailed(false);
    try {
      await confirm();
    } catch {
      setFailed(true);
      setBusy(false);
      submitting.current = false;
    }
  }
  return (
    <Modal title="退出本群" onClose={() => { if (!submitting.current) close(); }}>
      <div className="leave-dialog">
        <p>确定退出「<strong>{group.name}</strong>」？退出后将清除你在本群的草稿。</p>
        <p>你在本群发起的等待任务将取消，运行中的任务继续执行。历史消息和执行记录会保留。</p>
        <p>{isAdmin ? "退出成员身份后，你仍可以平台管理员身份访问本群。" : "退出后需重新受邀才能访问本群。你的账号和其他群权限不受影响。"}</p>
        {failed && <p role="alert">未能确认退出结果，请刷新后重试。</p>}
        <ButtonGroup>
          <UiButton type="button" disabled={busy} onClick={close}>取消</UiButton>
          <UiButton type="button" disabled={busy} variant="danger" onClick={() => void submit()}>
            {busy ? "正在退出…" : "确认退出"}
          </UiButton>
        </ButtonGroup>
      </div>
    </Modal>
  );
}
