//! 版本视图（设计 P06）：左侧版本列表 + 右侧详情。
//!
//! 查看历史记录和确认唯一当前版本是两个独立操作。

import { FormEvent, lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { api } from "../api";
import { FormField, UiButton } from "../components/ui";
import { currentVersion } from "./versionOwnership";
import type { Group, Member, ProjectVersion, VersionBoard, Wave } from "../types";

const VersionGitPanel = lazy(() => import("./VersionGitPanel"));

const PHASE_LABEL: Record<string, string> = {
  assign: "原始需求分配",
  clarify: "需求澄清",
  design: "需求设计",
  develop: "迭代开发",
  verify: "测试灰度验收",
  summary: "总结",
};

const STATUS_LABEL: Record<string, string> = {
  draft: "草稿",
  planning: "规划",
  asking: "Ask 中",
  ready: "待执行",
  wave_running: "执行中",
  paused: "已暂停",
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

export function VersionView({ group, members, senderMemberId, onError, onGotoChat }: Props) {
  const [board, setBoard] = useState<VersionBoard | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [candidate, setCandidate] = useState("");
  const [ignoredSuggestion, setIgnoredSuggestion] = useState("");
  const request = useRef<symbol | null>(null);
  const [releasing, setReleasing] = useState(false);
  const [draft, setDraft] = useState({ name: "", what: "", who: "", how: "", oneLiner: "" });

  const refresh = useCallback(async () => {
    const generation = Symbol();
    request.current = generation;
    try {
      const next = await api.getVersionBoard(group.id);
      if (generation !== request.current) return;
      setBoard(next);
      setSelectedId(currentVersion(next, group.id)?.id ?? null);
      setReleasing(false);
      setCandidate("");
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

  const wavesByVersion = useMemo(() => {
    const map = new Map<string, Wave[]>();
    for (const wave of board?.waves ?? []) {
      const list = map.get(wave.versionId) ?? [];
      list.push(wave);
      map.set(wave.versionId, list);
    }
    return map;
  }, [board?.waves]);

  const run = async (key: string, fn: () => Promise<void>) => {
    if (busy) return;
    const generation = request.current;
    setBusy(key);
    try {
      await fn();
      if (generation === request.current) await refresh();
    } catch (e) {
      if (generation === request.current) onError(e instanceof Error ? e.message : String(e));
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

  const saveRoadmap = (version: ProjectVersion, event: FormEvent) => {
    event.preventDefault();
    const form = new FormData(event.target as HTMLFormElement);
    void run(`road-${version.id}`, async () => {
      await api.updateVersionRoadmap(version.id, {
        name: String(form.get("name") || version.name),
        what: String(form.get("what") || ""),
        who: String(form.get("who") || ""),
        how: String(form.get("how") || ""),
        oneLiner: String(form.get("oneLiner") || ""),
        requesterMemberId: senderMemberId ?? undefined,
      });
    });
  };

  if (loading) return <div className="version-view loading">加载版本页…</div>;
  if (!board) return <div className="version-view empty-chat">无法加载版本板</div>;

  const admin = members.find((member) => member.id === board.adminMemberId);
  const versions = board.versions.filter(v => v.groupId === group.id);
  const active = currentVersion(board, group.id);
  const selected = versions.find(version => version.id === selectedId) ?? null;
  const conflicts = board.conflictVersionIds ?? [];
  const candidates = conflicts.map(id => versions.find(v => v.id === id)).filter(v => !!v && v.status !== "released" && v.releasedAt == null);
  const canCreate = board.canManage === true && board.activeVersionId === null && conflicts.length === 0;
  const canManage = board.canManage === true && !!active && active.id === selectedId;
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
      </header>

      <section className="version-ownership">
        <strong>{active ? `当前版本 · ${active.name}` : conflicts.length ? "待选择当前版本" : "暂无活动版本"}</strong>
        {conflicts.length > 0 && <>
          <p>当前项目存在多个未发布版本。确认后，只有选中的版本可以修改，其余版本保留为只读历史。</p>
          {board.canManage && <>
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
        {!active && !conflicts.length && <p>创建下一版本后，可以回到协作重新发送需求。</p>}
        {!board.canManage && <p>仅群创建者和平台管理员可以管理版本。</p>}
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
        {board.canManage && !senderMemberId && <p>请先将当前账号加入本群，再发起 Ask 或执行 Wave。</p>}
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
            <UiButton type="button" disabled={!!busy} onClick={() => setIgnoredSuggestion(suggestion.runId)}>暂时忽略</UiButton>
          </div>
        </section>
      )}
      {(board.workspaceSharedWith?.length ?? 0) > 0 && (
        <div className="version-banner warn">
          多个项目群指向同一工作区时，Git Tag 时间线会看起来一样；左侧版本列表仍只属于本群。
        </div>
      )}
      {!board.adminMemberId && (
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
                    onClick={() => { setSelectedId(version.id); setCandidate(""); setReleasing(false); }}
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
                  key={JSON.stringify([selected.id, group.workspacePath, board.workspacePath, canManage])}
                  version={selected}
                  binding={board.gitBindings?.[selected.id]}
                  gitAvailable={board.git.isGitRepo}
                  canManage={canManage}
                  busy={!!busy}
                  onSave={binding => void run("git", async () => { await api.setVersionGit(selected.id, binding); })}
                />
              </Suspense>
              <form key={selected.id} className="version-roadmap" onSubmit={(e) => saveRoadmap(selected, e)}>
                <label>名称<input name="name" defaultValue={selected.name} disabled={!canManage} /></label>
                <label>一句话<input name="oneLiner" defaultValue={selected.oneLiner} disabled={!canManage} /></label>
                <label>What<textarea name="what" defaultValue={selected.what} disabled={!canManage} rows={3} /></label>
                <label>Who<textarea name="who" defaultValue={selected.who} disabled={!canManage} rows={2} /></label>
                <label>How<textarea name="how" defaultValue={selected.how} disabled={!canManage} rows={2} /></label>
                {canManage && (
                  <div className="version-actions">
                    <button type="submit" className="pm-btn sm" disabled={!!busy}>保存 Roadmap</button>
                    {(selected.status === "planning" || selected.status === "asking") && (
                      <button
                        type="button"
                        className="pm-btn primary sm"
                        disabled={!!busy || !senderMemberId}
                        onClick={() => void run(`ask-${selected.id}`, async () => {
                          if (!senderMemberId) throw new Error("无发送者");
                          await api.startVersionAsk(selected.id, senderMemberId);
                          onGotoChat?.();
                        })}
                      >
                        {selected.status === "asking" ? "继续 Ask" : "开始 Ask"}
                      </button>
                    )}
                    {selected.status === "asking" && (
                      <>
                        <button type="button" className="pm-btn sm" disabled={!!busy} onClick={() => void run(`cancel-${selected.id}`, () => api.cancelVersionAsk(selected.id).then(() => undefined))}>
                          退出 Ask
                        </button>
                        <button
                          type="button"
                          className="pm-btn primary sm"
                          disabled={!!busy}
                          onClick={() => void run(`waves-${selected.id}`, async () => {
                            await api.approveVersionWaves(selected.id);
                          })}
                        >
                          确认默认 Waves
                        </button>
                      </>
                    )}
                    {(selected.status === "ready" || selected.status === "wave_running" || selected.status === "paused") && (
                      <>
                        <button type="button" className="pm-btn primary sm" disabled={!!busy || !senderMemberId} onClick={() => void run(`vplay-${selected.id}`, async () => {
                          if (!senderMemberId) throw new Error("无发送者");
                          await api.playVersion(selected.id, senderMemberId);
                          onGotoChat?.();
                        })}>▶ 播放 Roadmap</button>
                        <button type="button" className="pm-btn sm" disabled={!!busy} onClick={() => void run(`vpause-${selected.id}`, () => api.pauseVersion(selected.id).then(() => undefined))}>⏸ 暂停</button>
                      </>
                    )}
                    {selected.status === "awaiting_release" && (releasing ? (
                      <div className="version-release" role="group" aria-label="发布确认">
                        <p>发布后，{selected.name} 将永久锁定。历史保留，下一版本需要手动创建。本操作只记录发布状态。</p>
                        <UiButton type="button" disabled={!!busy} onClick={() => setReleasing(false)}>取消</UiButton>
                        <UiButton type="button" variant="primary" disabled={!!busy}
                          onClick={() => void run(`rel-${selected.id}`, () => api.releaseVersion(selected.id).then(() => undefined))}>
                          确认发布
                        </UiButton>
                      </div>
                    ) : (
                      <UiButton type="button" disabled={!!busy} onClick={() => setReleasing(true)}>标记已发布</UiButton>
                    ))}
                  </div>
                )}
              </form>

              <div className="wave-list">
                <h3>Waves</h3>
                {waves.length === 0 ? (
                  <p className="version-workspace-hint">还没有 Wave。Ask 完成后可确认默认 Waves。</p>
                ) : (
                  waves.map((wave) => (
                    <div key={wave.id} className={`wave-row ${wave.playState}`}>
                      <div>
                        <strong>W{wave.idx}. {wave.title}</strong>
                        <span>{wave.status} · {PHASE_LABEL[wave.phase] ?? wave.phase}</span>
                        {wave.summary && <p>{wave.summary}</p>}
                      </div>
                      {canManage && (
                        <div className="version-actions">
                          {wave.playState !== "playing" ? (
                            <button type="button" className="pm-btn sm" disabled={!!busy || !senderMemberId} title="播放" onClick={() => void run(`wplay-${wave.id}`, async () => {
                              if (!senderMemberId) throw new Error("无发送者");
                              await api.playWave(wave.id, senderMemberId);
                              onGotoChat?.();
                            })}>▶</button>
                          ) : (
                            <button type="button" className="pm-btn sm" disabled={!!busy} onClick={() => void run(`wpause-${wave.id}`, () => api.pauseWave(wave.id).then(() => undefined))}>⏸</button>
                          )}
                          <button type="button" className="pm-btn sm" disabled={!!busy} onClick={() => void run(`wadv-${wave.id}`, () => api.advanceWave(wave.id).then(() => undefined))}>下一阶段</button>
                        </div>
                      )}
                    </div>
                  ))
                )}
              </div>
            </>
          )}
        </section>
      </div>
    </div>
  );
}
