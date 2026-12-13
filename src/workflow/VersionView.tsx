//! 版本视图（设计 P06）：左侧版本列表 + 右侧详情。
//!
//! 查看历史记录和确认唯一当前版本是两个独立操作。

import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { api } from "../api";
import { FormField, UiButton } from "../components/ui";
import { useRoadmapSession } from "./VersionScope";
import { currentVersion } from "./versionOwnership";
import type { Group, Member, VersionBoard, Wave } from "../types";

const RoadmapEditor = lazy(() => import("./RoadmapEditor"));
const VersionGitPanel = lazy(() => import("./VersionGitPanel"));

const STATUS_LABEL: Record<string, string> = {
  draft: "草稿",
  planning: "规划",
  asking: "Ask 中",
  ready: "待执行",
  wave_running: "执行中",
  paused: "已暂停",
  awaiting_acceptance: "待版本验收",
  awaiting_release: "待发布",
  released: "已发布",
};

interface Props {
  group: Group;
  members: Member[];
  senderMemberId: string | null;
  onError: (msg: string) => void;
  onGotoChat?: () => void;
}

export function VersionView(props: Props) {
  // Discard active confirmations and re-read permissions on both archive and restore.
  return <VersionHistory key={JSON.stringify([props.group.id, !!props.group.archived])} {...props} />;
}

function VersionHistory({ group, members, senderMemberId, onError, onGotoChat }: Props) {
  const [board, setBoard] = useState<VersionBoard | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [candidate, setCandidate] = useState("");
  const [ignoredSuggestion, setIgnoredSuggestion] = useState("");
  const request = useRef<symbol | null>(null);
  const { activity } = useRoadmapSession();
  const lastActivity = useRef(activity);
  const [draft, setDraft] = useState({ name: "", what: "", who: "", how: "", oneLiner: "" });

  const refresh = useCallback(async (preserve = false) => {
    const generation = Symbol();
    request.current = generation;
    try {
      const next = await api.getVersionBoard(group.id);
      if (generation !== request.current) return;
      setBoard(next);
      setSelectedId(old => preserve && old && next.versions.some(v => v.id === old && v.groupId === group.id)
        ? old : currentVersion(next, group.id)?.id ?? null);
      if (!preserve) setCandidate("");
    } catch (e) {
      if (generation === request.current) onError(e instanceof Error ? e.message : String(e));
    } finally {
      if (generation === request.current) setLoading(false);
    }
  }, [group.id, onError]);

  useEffect(() => {
    void refresh();
    return () => { request.current = null; };
  }, [refresh, group.workspacePath]);

  // Request a fresh board on status or review transitions, never per streamed token.
  useEffect(() => {
    if (busy || activity === lastActivity.current) return;
    lastActivity.current = activity;
    void refresh(true);
  }, [activity, busy, refresh]);

  const wavesByVersion = useMemo(() => {
    const map = new Map<string, Wave[]>();
    for (const wave of board?.waves ?? []) {
      if (wave.groupId !== group.id) continue;
      const list = map.get(wave.versionId) ?? [];
      list.push(wave);
      map.set(wave.versionId, list);
    }
    return map;
  }, [board?.waves, group.id]);

  const run = async (key: string, fn: () => Promise<void>, report = onError) => {
    if (busy || group.archived || !board?.canManage) return;
    const generation = Symbol();
    request.current = generation;
    setBusy(key);
    try {
      await fn();
      if (generation === request.current) await refresh(key === "git-release");
    } catch (e) {
      if (generation === request.current) {
        report(e instanceof Error ? e.message : String(e));
        // A lost acknowledgement can still mean Git advanced. Check the receipt before offering another action.
        if (key === "git-release") await refresh(true);
      }
    } finally {
      setBusy(null);
    }
  };

  const onCreate = (mode: "create" | "import") =>
    run(`create-${mode}`, async () => {
      await api.createProjectVersion({
        groupId: group.id,
        mode,
        name: draft.name || undefined,
        what: draft.what || undefined,
        who: draft.who || undefined,
        how: draft.how || undefined,
        oneLiner: draft.oneLiner || undefined,
        requesterMemberId: senderMemberId ?? undefined,
      });
      setDraft({ name: "", what: "", who: "", how: "", oneLiner: "" });
    });

  const readOnly = group.archived && <p>本群已归档，仅可查看版本历史。</p>;
  if (loading) return <div className="version-view loading">{readOnly}加载版本页…</div>;
  if (!board) return <div className="version-view empty-chat">无法加载版本板</div>;

  const admin = members.find((member) => member.id === board.adminMemberId);
  const versions = board.versions.filter(v => v.groupId === group.id);
  const active = currentVersion(board, group.id);
  const selected = versions.find(version => version.id === selectedId) ?? null;
  const binding = selected ? board.gitBindings?.[selected.id] : undefined;
  const receipt = selected ? board.gitReleases?.[selected.id] : undefined;
  const conflicts = board.conflictVersionIds ?? [];
  const candidates = conflicts.map(id => versions.find(v => v.id === id)).filter(v => !!v && v.status !== "released" && v.releasedAt == null);
  const writable = !group.archived && board.canManage === true;
  const canCreate = writable && board.activeVersionId === null && conflicts.length === 0;
  const canManage = writable && !!active && active.id === selectedId;
  const canEditBinding = canManage && receipt?.status !== "pending";
  const suggestion = board.nextSuggestion;
  const source = versions.find(v => v.id === suggestion?.versionId);
  const showSuggestion = suggestion && source && ignoredSuggestion !== suggestion.runId && !conflicts.length &&
    (active ? active.id === source.id : source.status === "released");
  const candidateId = candidates.find(v => v?.id === candidate)?.id ?? "";
  const waves = selected ? (wavesByVersion.get(selected.id) ?? []) : [];

  return (
    <div className="version-view" role="region" aria-label="项目版本">
      <header className="version-head">
        <div>
          <p className="version-git">
            {board.git.isGitRepo
              ? `Git · HEAD ${(board.git.headSha || "").slice(0, 8)}${board.git.finishLastRound ? " · HEAD 与最新标签一致" : ""}`
              : "当前工作区未启用 Git"}
            {board.askingVersionId ? " · Ask 进行中" : ""}
            {admin ? ` · 管理员 ${admin.displayName}` : " · 未设管理员"}
          </p>
          {(board.workspacePath || group.workspacePath) && (
            <p className="version-workspace-hint">
              工作区 <code>{board.workspacePath || group.workspacePath}</code>
              {" · "}版本记录按本群隔离
              {(board.workspaceSharedWith?.length ?? 0) > 0
                ? ` · 与其他群共享该路径：${board.workspaceSharedWith!.join("、")}`
                : ""}
            </p>
          )}
        </div>
        <UiButton type="button" disabled={!!busy} onClick={() => void refresh(true)}>刷新进度</UiButton>
      </header>

      <section className="version-ownership">
        <strong>{active ? `当前版本 · ${active.name}` : conflicts.length ? "待选择当前版本" : "暂无活动版本"}</strong>
        {conflicts.length > 0 && <>
          <p>当前项目存在多个未发布版本。确认后，只有选中的版本可以修改，其余版本保留为只读历史。</p>
          {writable && <>
            <FormField label="选择当前版本">
              <select value={candidateId} disabled={!!busy} onChange={event => { setCandidate(event.target.value); setSelectedId(event.target.value); }}>
                <option value="">请选择</option>
                {candidates.map(v => v && <option key={v.id} value={v.id}>{v.name}</option>)}
              </select>
            </FormField>
            <UiButton type="button" variant="primary" disabled={!!busy || !candidateId}
              onClick={() => void run("select", async () => { await api.selectCurrentVersion(group.id, candidateId); })}>
              确认当前版本
            </UiButton>
          </>}
        </>}
        {readOnly}
        {!group.archived && !active && !conflicts.length && <p>创建下一版本后，可以回到协作重新发送需求。</p>}
        {!group.archived && !board.canManage && <p>仅群创建者和平台管理员可以管理版本。</p>}
        {canCreate && <>
          <FormField label="版本名称">
            <input value={draft.name} placeholder="例如 v1.3.0" onChange={event => setDraft({ ...draft, name: event.target.value })} />
          </FormField>
          <div className="version-actions">
            <UiButton type="button" variant="primary" disabled={!!busy || !board.adminMemberId}
              onClick={() => void onCreate("create")}>新建版本</UiButton>
            {board.git.isGitRepo && <UiButton type="button" disabled={!!busy || !board.adminMemberId}
              onClick={() => void onCreate("import")}>导入版本</UiButton>}
          </div>
        </>}
        {writable && !senderMemberId && <p>请先将当前账号加入本群，再发起 Ask 或执行 Wave。</p>}
      </section>
      {showSuggestion && (
        <section className="version-suggestion" aria-label="下一版本建议">
          <h3>下一版本建议 · {suggestion.name}</h3>
          <p>{suggestion.reason}</p>
          <p>来自 {source.name} 的管理员 Agent{active && "，当前版本发布后可采用"}。</p>
          <div className="version-actions">
            {canCreate && <UiButton type="button" variant="primary" disabled={!!busy || !board.adminMemberId}
              onClick={() => void run("adopt", async () => {
                await api.acceptVersionSuggestion(group.id, suggestion.runId);
                setDraft({ name: "", what: "", who: "", how: "", oneLiner: "" });
              })}>采用建议并新建</UiButton>}
            {!group.archived && <UiButton type="button" disabled={!!busy} onClick={() => setIgnoredSuggestion(suggestion.runId)}>暂时忽略</UiButton>}
          </div>
        </section>
      )}
      {(board.workspaceSharedWith?.length ?? 0) > 0 && (
        <div className="version-banner warn">
          多个项目群指向同一工作区时，Git Tag 时间线会看起来一样；左侧版本列表仍只属于本群。
        </div>
      )}
      {!group.archived && !board.adminMemberId && (
        <div className="version-banner warn">请先在成员面板设置管理员 Agent，否则无法 Ask / 执行 Wave。</div>
      )}
      {board.git.error && <div className="version-banner warn">{board.git.error}</div>}

      {canCreate && (
        <details className="version-draft">
          <summary>新建/导入时可选填 Roadmap 草稿</summary>
          <div className="version-draft-grid">
            <input placeholder="一句话需求" value={draft.oneLiner} onChange={(e) => setDraft({ ...draft, oneLiner: e.target.value })} />
            <textarea placeholder="What" value={draft.what} onChange={(e) => setDraft({ ...draft, what: e.target.value })} />
            <textarea placeholder="Who" value={draft.who} onChange={(e) => setDraft({ ...draft, who: e.target.value })} />
            <textarea placeholder="How" value={draft.how} onChange={(e) => setDraft({ ...draft, how: e.target.value })} />
          </div>
        </details>
      )}

      <div className="version-pane">
        <aside className="version-list" aria-label="版本列表">
          <h3>版本</h3>
          {versions.length === 0 ? (
            <p className="version-list-empty">
              {canCreate && board.git.isGitRepo && board.git.tags.length > 0 ? "暂无入库版本，可导入已有标签。" : "还没有版本。"}
            </p>
          ) : (
            <ul>
              {versions.map((version) => (
                <li key={version.id}>
                  <button
                    type="button"
                    className={`version-item${version.id === selectedId ? " is-active" : ""}`}
                    aria-current={version.id === selectedId}
                    aria-label={`查看版本 ${version.name}`}
                    disabled={!!busy}
                    onClick={() => { setSelectedId(version.id); setCandidate(""); }}
                  >
                    <span className="version-item-name">{version.name}</span>
                    <span className="version-item-meta">
                      <span>{STATUS_LABEL[version.status] ?? version.status}</span>
                      <span>{active?.id === version.id ? "当前版本" : conflicts.includes(version.id) ? "候选版本" : "只读历史"}</span>
                      {version.gitTag && !board.gitBindings?.[version.id] && <code>{version.gitTag}</code>}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </aside>

        <section className="version-detail" aria-label="版本详情">
          {!selected ? (
            <div className="version-empty">
              <p>选择版本可查看 Roadmap、Wave 与发布状态。</p>
              {board.git.tags.length > 0 && (
                <p className="version-workspace-hint">
                  检测到 Tag：{board.git.tags.slice(0, 6).map((tag) => tag.name).join("、")}
                </p>
              )}
            </div>
          ) : (
            <>
              <header className="version-detail-head">
                <div>
                  <h2>{selected.name}</h2>
                  <p className="version-detail-meta">
                    <span>{STATUS_LABEL[selected.status] ?? selected.status}</span>
                  </p>
                  {selected.oneLiner && <p className="version-oneliner">{selected.oneLiner}</p>}
                </div>
              </header>

              <Suspense fallback={<p>正在加载 Git 关联…</p>}>
                <VersionGitPanel
                  key={JSON.stringify([selected.id, group.workspacePath, board.workspacePath, canEditBinding])}
                  version={selected}
                  binding={binding}
                  gitAvailable={board.git.isGitRepo}
                  canManage={canEditBinding}
                  busy={!!busy}
                  onSave={binding => void run("git", async () => { await api.setVersionGit(selected.id, binding); })}
                />
              </Suspense>
              <Suspense fallback={<p>正在加载路线图…</p>}>
                <RoadmapEditor
                  key={JSON.stringify([selected.id, canManage])}
                  version={selected}
                  clarification={selected.id === active?.id && board.clarification?.versionId === selected.id &&
                    board.clarification.adminMemberId === board.adminMemberId ? board.clarification : null}
                  waves={waves}
                  progress={board.waveProgress}
                  acceptance={board.acceptance?.find(item => item.versionId === selected.id)}
                  binding={binding}
                  receipt={receipt}
                  workspacePath={board.workspacePath ?? group.workspacePath}
                  inheritance={board.inheritances?.find(item => item.versionId === selected.id)}
                  members={members}
                  canManage={canManage}
                  senderMemberId={senderMemberId}
                  busy={!!busy}
                  run={run}
                  onGotoChat={() => { if (request.current) onGotoChat?.(); }}
                />
              </Suspense>
            </>
          )}
        </section>
      </div>
    </div>
  );
}
