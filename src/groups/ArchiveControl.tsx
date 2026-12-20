import { useContext, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api } from "../api";
import { ButtonGroup, Icon, Modal, UiButton } from "../components/ui";
import type { Group } from "../types";
import { GroupDirectory } from "./GroupProfileSettings";
import { archiveForbidden, canArchive, confirmArchive, loadArchive, type ArchivePreview } from "./groupArchive";
import "./archive.css";

type Props = { group: Group; onArchive?: (updated: Group) => void };

export function ArchiveControl({ group, onArchive }: Props) {
  const directory = useContext(GroupDirectory);
  const [open, setOpen] = useState(false);
  const allowed = canArchive(group, directory?.profiles.get(group.id));
  useEffect(() => { setOpen(false); }, [allowed, group.id, group.archived]);
  if (!allowed || !onArchive) return null;
  const label = group.archived ? "恢复群组" : "归档群组";
  return <>
    <button type="button" className="group-archive-btn" title={label} aria-label={label}
      data-archive-id={group.id} onClick={() => setOpen(true)}><Icon name={group.archived ? "restore" : "archive"} size={16} /></button>
    {open && createPortal(<ArchiveDialog group={group} onArchive={onArchive} close={() => setOpen(false)} />, document.body)}
  </>;
}

function ArchiveDialog({ group, onArchive, close }: Required<Props> & { close: () => void }) {
  const [preview, setPreview] = useState<ArchivePreview>();
  const [notice, setNotice] = useState("");
  const [revision, reload] = useState(0);
  const [busy, setBusy] = useState(false);
  const submitting = useRef(false);
  const failure = (reason: unknown) => {
    setPreview(undefined);
    setNotice((reason instanceof Error ? reason.message : String(reason)) === archiveForbidden
      ? archiveForbidden : "无法核实群内工作，请刷新后重试。");
  };
  useEffect(() => {
    let active = true;
    setPreview(undefined);
    setNotice("");
    void loadArchive(api, group).then(value => {
      if (active) setPreview(value);
    }).catch(reason => { if (active) failure(reason); });
    return () => { active = false; };
  }, [group.id, group.archived, revision]);

  async function apply() {
    if (submitting.current || !preview) return;
    submitting.current = true;
    setBusy(true);
    try {
      const result = await confirmArchive(api, group, preview);
      if (result.group) {
        onArchive(result.group);
        close();
      } else {
        setPreview(result.preview);
        setNotice(result.notice);
      }
    } catch (reason) {
      failure(reason);
    } finally {
      submitting.current = false;
      setBusy(false);
    }
  }

  return <Modal title={group.archived ? "恢复群组" : "归档群组"} onClose={() => { if (!submitting.current) close(); }}>
    <div className="archive-dialog">
      <strong>{group.name}</strong>
      {notice && <p role="alert">{notice}</p>}
      {preview ? <ArchiveSummary preview={preview} busy={busy} cancel={close}
        confirm={() => void apply()} reload={() => reload(n => n + 1)} /> : <>
        {!notice && <p role="status">正在核实群内工作…</p>}
        <ButtonGroup>
          <UiButton onClick={close}>取消</UiButton>
          {notice && <UiButton onClick={() => reload(n => n + 1)}>刷新</UiButton>}
        </ButtonGroup>
      </>}
    </div>
  </Modal>;
}

export function ArchiveSummary({ preview, busy, cancel, confirm, reload }: {
  preview: ArchivePreview; busy: boolean; cancel: () => void; confirm: () => void; reload: () => void;
}) {
  return <>
    <dl>
      <dt>运行中</dt><dd>{preview.running}</dd>
      <dt>排队中</dt><dd>{preview.queued}</dd>
      <dt>待审任务</dt><dd>{preview.waiting}</dd>
      <dt>活动目标</dt><dd>{preview.goals}</dd>
    </dl>
    {preview.blockedReason ? <p role="alert">{preview.blockedReason}</p> : <>
      {preview.confirmation && <p>确认后将中断运行中的任务，取消排队、待审任务并终止活动目标。已写入的更改不会回滚。</p>}
      <p>{preview.archived ? "归档后停止发言和派发任务，保留成员关系和历史。" : "恢复后可以重新发言和派发任务，保留历史。"}已终止的任务和目标不会自动重启。</p>
    </>}
    <ButtonGroup>
      <UiButton type="button" disabled={busy} onClick={cancel}>取消</UiButton>
      {preview.blockedReason ? <UiButton type="button" onClick={reload}>刷新</UiButton>
        : <UiButton type="button" variant={preview.confirmation ? "danger" : "primary"} disabled={busy} onClick={confirm}>
          {busy ? "处理中…" : preview.archived ? "确认归档" : "确认恢复"}
        </UiButton>}
    </ButtonGroup>
  </>;
}

export function ArchivedNotice() {
  return <p className="archived-notice" role="status">本群已归档，仅可查看历史。</p>;
}
