import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api } from "../api";
import { displayReply } from "../chat/chatUi";
import { isRetiredCommand } from "../marketing/retired";
import { Modal, UiButton } from "../components/ui";
import type { GroupState, ProjectVersion, VersionBoard, Waiting, WaitingInput } from "../types";
import { currentVersion } from "./versionOwnership";

export interface VersionBlock {
  groupId: string;
  message: string;
  input?: WaitingInput;
}

type Props = {
  state: GroupState;
  actor: string | null;
  notice: VersionBlock | null;
  onStored: () => void;
  onDismiss: () => void;
  onVersions: () => void;
  onSent: () => Promise<void>;
  onBoard: (board: VersionBoard) => void;
};

function describe(reason: unknown) {
  return reason instanceof Error ? reason.message : String(reason);
}

// The parent keys this component by group and authenticated human member.
// A creator or platform administrator never substitutes for the private author.
export default function WaitingRequests({ state, actor, notice, onStored, onDismiss, onVersions, onSent, onBoard }: Props) {
  const groupId = state.group.id;
  const [items, setItems] = useState<Waiting[]>([]);
  const [version, setVersion] = useState<ProjectVersion | null>(null);
  const [open, setOpen] = useState(false);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [removing, setRemoving] = useState("");
  const generation = useRef<symbol | null>(null);
  const [loaded, setLoaded] = useState(false);
  const writing = useRef(false);
  const original = useRef(notice);
  useLayoutEffect(() => { original.current = notice; }, [notice]);

  useEffect(() => {
    const token = Symbol();
    generation.current = token;
    if (actor) {
      api.listWaitingRequests(groupId).then(result => {
        if (generation.current === token) {
          setItems(result.filter(r => r.groupId === groupId && r.senderMemberId === actor));
        }
      }).catch(reason => { if (generation.current === token) setError(describe(reason)); });
    }
    return () => { generation.current = null; };
  }, [groupId, actor]);

  const close = () => {
    if (writing.current) return;
    generation.current = Symbol();
    setOpen(false);
    setLoading(false);
    setRemoving("");
    setError("");
  };

  const show = async () => {
    if (!actor || writing.current) return;
    const token = Symbol();
    generation.current = token;
    setOpen(true);
    setLoaded(false);
    setLoading(true);
    setRemoving("");
    setVersion(null);
    setError("");
    try {
      const [requests, board] = await Promise.all([api.listWaitingRequests(groupId), api.getVersionBoard(groupId)]);
      if (generation.current !== token) return;
      setItems(requests.filter(r => r.groupId === groupId && r.senderMemberId === actor));
      setLoaded(true);
      setVersion(currentVersion(board, groupId));
      onBoard(board);
    } catch (reason) {
      if (generation.current === token) setError(describe(reason));
    } finally {
      if (generation.current === token) setLoading(false);
    }
  };

  const canSend = version && ["planning", "ready", "wave_running", "awaiting_acceptance"].includes(version.status);

  const write = async (action: "save" | "remove" | "send", item?: Waiting) => {
    if (writing.current || !actor || !generation.current || (state.group.archived && action !== "remove")) return;
    const token = Symbol();
    generation.current = token;
    writing.current = true;
    setBusy(true);
    setError("");
    try {
      if (action === "save") {
        if (notice?.input?.senderMemberId !== actor || notice.groupId !== groupId || isRetiredCommand(notice.input.content)) return;
        const saved = await api.saveWaitingRequest(groupId, notice.input);
        if (generation.current !== token || saved.groupId !== groupId || saved.senderMemberId !== actor) return;
        setItems(previous => [saved, ...previous.filter(row => row.id !== saved.id)]);
        if (original.current === notice) onStored();
        else onDismiss();
        return;
      }
      if (!item || item.groupId !== groupId || item.senderMemberId !== actor) return;
      if (action === "send") {
        if (!version || !canSend || isRetiredCommand(item.content)) return;
        await api.sendWaitingRequest(groupId, item.id, version.id);
      } else {
        await api.removeWaitingRequest(groupId, item.id);
      }
      if (generation.current !== token) return;
      const remaining = items.filter(row => row.id !== item.id);
      setItems(remaining);
      setRemoving("");
      if (!remaining.length) setOpen(false);
      if (action === "send") await onSent();
    } catch (reason) {
      if (generation.current === token) {
        setError(describe(reason));
        if (action === "send") setVersion(null);
      }
    } finally {
      writing.current = false;
      if (generation.current === token) setBusy(false);
    }
  };

  const member = (id: string) => state.members.find(candidate => candidate.id === id)?.displayName;
  const authorOf = (id: string) => {
    const message = state.messages.find(m => m.id === id);
    return message && member(message.senderMemberId);
  };
  const disabled = busy || !!state.group.archived;

  return <>
    {notice && (
      <div role="alert" className="version-send-notice">
        <span>{notice.message}草稿已保留。</span>
        {actor && notice.input && notice.input.senderMemberId === actor && !isRetiredCommand(notice.input.content) &&
          <UiButton type="button" disabled={disabled} onClick={() => void write("save")}>暂存需求</UiButton>}
        <UiButton type="button" disabled={busy} onClick={onVersions}>前往版本</UiButton>
        <UiButton type="button" disabled={busy} onClick={onDismiss}>关闭</UiButton>
      </div>
    )}
    {!open && error && <p role="alert" className="waiting-error">{error}</p>}
    {actor && (items.length > 0 || error) &&
      <UiButton type="button" className="waiting-trigger" disabled={busy} onClick={() => void show()}>
        待发送需求 · {items.length || "重试"}
      </UiButton>}
    {open && actor && createPortal(
      <Modal title="待发送需求" onClose={close}>
        <div className="waiting-requests">
          <p>仅自己可见。请核对版本和执行者，确认后才会发到群内。</p>
          <div className="version-actions">
            <UiButton type="button" disabled={busy || loading} onClick={() => void show()}>刷新版本</UiButton>
            <UiButton type="button" disabled={busy} onClick={onVersions}>前往版本</UiButton>
          </div>
          {error && <p role="alert" className="waiting-error">{error}</p>}
          {loading ? <p role="status">正在核对版本和待发送需求…</p> : loaded && <>
            <strong role="status">{version ? "目标版本 · " + version.name : "请先创建或选择当前版本，再刷新确认。"}</strong>
            {version && !canSend && <p>当前版本暂不能接收需求，请稍后刷新。</p>}
            {items.length === 0 && !error && <p>没有待发送需求。</p>}
            {items.map(item => (
              <article key={item.id}>
                <strong>原执行者 · {item.targetMemberIds.map(id => member(id) ?? "原成员不可用").join(" → ")}</strong>
                <p>{displayReply(item.content, authorOf)}</p>
                <div className="version-actions">
                  {removing === item.id ? <>
                    <span>撤销后会删除这条暂存内容。</span>
                    <UiButton type="button" disabled={busy} onClick={() => setRemoving("")}>取消</UiButton>
                    <UiButton type="button" disabled={busy} variant="danger"
                      onClick={() => void write("remove", item)}>确认撤销</UiButton>
                  </> : <>
                    {isRetiredCommand(item.content) ? <span>该命令已停用。</span> :
                      canSend && <UiButton type="button" disabled={disabled} variant="primary"
                      onClick={() => void write("send", item)}>确认发送</UiButton>}
                    <UiButton type="button" disabled={busy} onClick={() => setRemoving(item.id)}>撤销暂存</UiButton>
                  </>}
                </div>
              </article>
            ))}
          </>}
        </div>
      </Modal>, document.body,
    )}
  </>;
}
