import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { ButtonGroup, FormField, UiButton } from "../components/ui";
import type { Group } from "../types";
import { confirmDeletion, loadDeletion, type DeletionPreview } from "./groupDeletion";

type Props = { group: Group; onDeleted: (id: string) => void };

export function ProjectDeletion({ group, onDeleted }: Props) {
  const [open, setOpen] = useState(false);
  if (!open) return <ButtonGroup align="start">
    <UiButton type="button" variant="danger" onClick={() => setOpen(true)}>永久删除项目群</UiButton>
  </ButtonGroup>;

  return <DeletionPreviewPane group={group} onDeleted={onDeleted} cancel={() => setOpen(false)} />;
}

const lifetime = 5 * 60_000;
const expired = "本次确认已过期，请重新预览并输入群名称。";

function DeletionPreviewPane({ group, onDeleted, cancel }: Props & { cancel: () => void }) {
  const [revision, reload] = useState(0);
  const [preview, setPreview] = useState<DeletionPreview>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const submitting = useRef(false);
  const deadline = useRef(0);

  function retry() {
    setPreview(undefined);
    setError("");
    reload(value => value + 1);
  }

  function invalidate(reason: string) {
    setPreview(undefined);
    setError(reason);
  }

  useEffect(() => {
    let active = true;
    deadline.current = Date.now() + lifetime;
    const timer = window.setTimeout(() => {
      if (!submitting.current) {
        active = false;
        invalidate(expired);
      }
    }, lifetime);
    void loadDeletion(api, group).then(result => {
      if (active) setPreview(result);
    }, () => {
      if (active) invalidate("无法核实项目状态或权限，请刷新群资料后再试。");
    });
    return () => { active = false; window.clearTimeout(timer); };
  }, [group.id, revision]);

  async function submit(input: string) {
    if (submitting.current || !preview) return;
    if (Date.now() >= deadline.current) return invalidate(expired);
    submitting.current = true;
    setBusy(true);
    try {
      const id = await confirmDeletion(api, group, preview, input);
      onDeleted(id);
    } catch {
      // A lost response can mean the transaction committed. Never replay a destructive request.
      invalidate("无法确认删除结果。群内工作、权限或确认值可能已变化，请重新预览并核对。");
      submitting.current = false;
      setBusy(false);
    }
  }

  return <section className="project-deletion" aria-label="永久删除项目群">
    <strong>永久删除项目群</strong>
    {preview ? <DeletionSummary preview={preview} cancel={cancel} retry={retry} busy={busy}
      confirm={name => void submit(name)} /> : <>
      {error ? <p role="alert">{error}</p> : <p role="status">正在核实项目和群内工作…</p>}
      <ButtonGroup>
        <UiButton type="button" onClick={cancel}>取消</UiButton>
        {error && <UiButton type="button" onClick={retry}>重新预览</UiButton>}
      </ButtonGroup>
    </>}
  </section>;
}

export function DeletionSummary({ preview, busy, cancel, retry, confirm }: {
  preview: DeletionPreview; busy: boolean; cancel: () => void; retry: () => void; confirm: (name: string) => void;
}) {
  const [input, setInput] = useState("");
  const blocked = !!preview.blockedReason || !preview.confirmation;
  return <>
    <dl>
      <dt>群名称</dt><dd><bdi>{preview.name}</bdi></dd>
      <dt>群编号</dt><dd><code>{preview.groupId}</code></dd>
      <dt>工作目录</dt><dd><code>{preview.workspacePath || "未绑定"}</code></dd>
      <dt>归档状态</dt><dd>{preview.archived ? "已归档" : "未归档"}</dd>
      <dt>运行中</dt><dd>{preview.running}</dd>
      <dt>排队中</dt><dd>{preview.queued}</dd>
      <dt>待审任务</dt><dd>{preview.waiting}</dd>
      <dt>活动目标</dt><dd>{preview.goals}</dd>
    </dl>
    <p>群名和工作目录可能相同，请核对群编号。删除后不可恢复。</p>
    <p>将终止本群工作，清除消息、运行、版本、路线图、目标、成员关系、邀请、规则和关联草稿。</p>
    <p>保留账号、其他群、工作目录、Git 和文件记忆。项目知识加密保留，其他群无法读取。已写入的文件不会回滚。</p>
    {blocked ? <p role="alert">{preview.blockedReason || "无法确认删除，请重新预览。"}</p> :
      <FormField label="输入群名称" hint="请准确输入上方群名称。确认值有效期为 5 分钟。">
        <input autoComplete="off" spellCheck={false} disabled={busy} value={input}
          onChange={event => setInput(event.target.value)} />
      </FormField>}
    <ButtonGroup>
      <UiButton type="button" disabled={busy} onClick={cancel}>取消</UiButton>
      {blocked ? <UiButton type="button" onClick={retry}>重新预览</UiButton> :
        <UiButton type="button" variant="danger" disabled={busy || input !== preview.name}
          onClick={() => confirm(input)}>{busy ? "正在删除…" : "确认永久删除"}</UiButton>}
    </ButtonGroup>
  </>;
}
