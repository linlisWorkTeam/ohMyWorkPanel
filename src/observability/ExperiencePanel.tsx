import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api } from "../api";
import { ButtonGroup, FormField, Modal, PageHeader, PageShell, UiButton } from "../components/ui";
import { readError } from "../components/uiShared";
import type { Experience, Member } from "../types";
import "./knowledge.css";

interface ExperiencePanelProps {
  groupId: string;
  members: Member[];
  project?: {
    adminId: string | null;
    senderId: string | null;
    onSend: (text: string, administratorId: string) => Promise<void>;
  };
}

type Request = { action: "新增"; item?: never } | { action: "修改" | "删除"; item: Experience };

const limit = 50;

export function ExperiencePanel(props: ExperiencePanelProps) {
  const { groupId, members, project } = props;
  const admin = members.find(m => m.id === project?.adminId && m.isActive && !m.systemLocked &&
    (m.kind === "agent" || m.kind === "chatbot"));
  // A different actor, administrator or group must not inherit the previous draft.
  return <KnowledgeList key={JSON.stringify([groupId, project?.senderId, admin?.id])} {...props} admin={admin} />;
}

function KnowledgeList({ groupId, members, project, admin }: ExperiencePanelProps & { admin?: Member }) {
  const [items, setItems] = useState<Experience[]>([]);
  const [search, setSearch] = useState("");
  const [term, setTerm] = useState("");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [request, setRequest] = useState<Request | null>(null);
  const active = useRef(false);
  const latest = useRef(0);
  const allowed = !!project?.senderId && !!admin;

  const lookup = useCallback(async (query: string) => {
    const generation = ++latest.current;
    setError("");
    setLoading(true);
    try {
      const records = await api.queryExperiences(groupId, query || undefined, limit);
      if (!active.current || generation !== latest.current) return;
      const current = records.filter(item => item.groupId === groupId);
      setItems(current);
      setTerm(query);
      return current;
    } catch (reason) {
      if (active.current && generation === latest.current) setError(readError(reason));
      throw reason;
    } finally {
      if (active.current && generation === latest.current) setLoading(false);
    }
  }, [groupId]);

  useEffect(() => {
    active.current = true;
    void lookup("").catch(() => {});
    return () => { active.current = false; };
  }, [lookup]);

  const title = project ? "项目知识" : "历史经验";
  const action = allowed && <UiButton variant="primary" onClick={() => setRequest({ action: "新增" })}>请求新增</UiButton>;
  return (
    <PageShell density="compact" className="knowledge-page" role="region" aria-label={title}>
      {project && <PageHeader title={title} actions={action} description={
        !project.senderId ? "你尚未绑定本群成员，仅可查看。" : !admin ? "本群暂无可用的管理员 Agent，仅可查看。" :
          "向群聊发送维护请求，由管理员 Agent " + admin.displayName + " 处理。历史经验也可在这里搜索。"
      } />}
      <form className="knowledge-search" onSubmit={e => {
        e.preventDefault();
        void lookup(search.trim()).catch(() => {});
      }}>
        <input type="search" aria-label={"搜索" + title} value={search} placeholder="搜索标题、正文或标签"
          onChange={e => setSearch(e.target.value)} />
        <UiButton type="submit">搜索</UiButton>
      </form>
      {error ? <p role="alert">{error}</p> : loading ? <p role="status">正在查询…</p> :
        !items.length ? <p role="status">{term ? "没有匹配的条目，试试其他关键词。" : "暂无" + title + "。"}</p> :
        items.map(item => (
          <article key={item.id}>
            <h2>{item.title}</h2>
            <small>{members.find(m => m.id === item.sourceMemberId)?.displayName ?? "历史成员"} · {new Date(item.updatedAt).toLocaleString("zh-CN")}</small>
            <p>{item.content}</p>
            {item.tags && <small>标签 · {item.tags}</small>}
            {allowed && /^\S+$/.test(item.id) && Number.isSafeInteger(item.updatedAt) && item.updatedAt >= 0 &&
              <ButtonGroup>
                <UiButton onClick={() => setRequest({ action: "修改", item })}>请求修改</UiButton>
                <UiButton onClick={() => setRequest({ action: "删除", item })}>请求删除</UiButton>
              </ButtonGroup>}
          </article>
        ))}
      {!loading && !error && items.length === limit && <p>仅显示前 {limit} 条，可用关键词缩小范围。</p>}
      {allowed && request && <KnowledgeDraft request={request} admin={admin} onClose={() => setRequest(null)}
        onSend={async content => {
          if (request.item) {
            const current = await lookup(term);
            if (!current) return;
            const updated = current.find(item => item.id === request.item.id);
            if (updated?.updatedAt !== request.item.updatedAt) {
              throw new Error("条目已变化或不在查询结果中。请复制草稿，取消后核对最新条目再发起请求。");
            }
          }
          await project.onSend(content, admin.id);
        }} />}
    </PageShell>
  );
}

function KnowledgeDraft({ request: { action, item }, admin, onClose, onSend }: {
  request: Request;
  admin: Member;
  onClose: () => void;
  onSend: (text: string) => Promise<void>;
}) {
  const [body, setBody] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const text = body.trim();
  const length = Array.from(text).length;
  const submit = async () => {
    if (!length || length > 8000 || busy) return;
    setBusy(true);
    setError("");
    try {
      const header = "请" + action + "项目知识" + (item ? " " + item.id + " " + item.updatedAt : "");
      await onSend(header + "\n" + text);
      onClose();
    } catch (reason) {
      setError(readError(reason));
    } finally {
      setBusy(false);
    }
  };
  return createPortal(
    <Modal title="项目知识请求" onClose={() => { if (!busy) onClose(); }}>
      <div className="knowledge-draft">
        <strong>请{action}项目知识{item && " · " + item.title}</strong>
        <p>全群成员可见，仅交给管理员 Agent {admin.displayName} 处理。请在群聊中查看结果。</p>
        <FormField label="请求内容" hint={length + " / 8000 字"}>
          <textarea rows={5} value={body} disabled={busy} onChange={e => setBody(e.target.value)}
            placeholder={action === "删除" ? "说明删除原因" : "写下要" + action + "的知识内容"} />
        </FormField>
        {error && <p role="alert">{error}</p>}
        <ButtonGroup>
          <UiButton disabled={busy} onClick={onClose}>取消</UiButton>
          <UiButton variant="primary" disabled={!length || length > 8000 || busy} onClick={submit}>
            {busy ? "发送中…" : "发送到群聊"}
          </UiButton>
        </ButtonGroup>
      </div>
    </Modal>,
    document.body,
  );
}
