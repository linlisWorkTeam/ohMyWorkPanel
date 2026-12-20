import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../api";
import { ButtonGroup, FormField, PageHeader, PageSection, PageShell, UiButton } from "../components/ui";
import type { Group, Member } from "../types";
import { GoalDetail, AutoAdvance, type GoalAction } from "./GoalDetail";
import { goalVersions, occupiesSlot, pendingChange, projectGoals, selectedGoal, type GoalVersions } from "./goalState";
import { formatTime, GOAL_STATUS_LABEL } from "./labels";
import type { GoalList } from "./useGoalList";
import "./goals.css";

type Props = { group: Group; members?: Member[]; feed: GoalList; canManage: boolean };

export function GoalsPage(props: Props) {
  return <GoalHistory key={JSON.stringify([props.group.id, !!props.group.archived])}
    {...props} canManage={props.canManage && !props.group.archived} />;
}

function GoalHistory({ group, members, feed, canManage }: Props) {
  const project = projectGoals(group);
  const [selectedId, select] = useState<string>();
  const [creating, setCreating] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [versions, setVersions] = useState<GoalVersions>();
  const [versionError, setVersionError] = useState(false);
  const latest = useRef<symbol | null>(null);
  const active = useRef(false);
  const groupId = group.id;
  const { items, refresh } = feed;
  const selected = items.find(goal => goal.id === selectedId) ?? selectedGoal(items);
  const open = project && !group.archived;

  const versionsForGroup = useCallback(async () => {
    if (!project) return;
    const token = Symbol();
    latest.current = token;
    try {
      const board = await api.getVersionBoard(groupId);
      if (token !== latest.current) return;
      setVersions(goalVersions(board, groupId));
      setVersionError(false);
    } catch {
      if (token !== latest.current) return;
      setVersions(undefined);
      setVersionError(true);
    }
  }, [groupId, project]);

  useEffect(() => {
    active.current = true;
    void versionsForGroup();
    void refresh();
    return () => { active.current = false; latest.current = null; };
  }, [versionsForGroup, refresh]);

  // Changing group or account unmounts this page. Never let a late mutation
  // select or refresh another group's objective.
  const act: GoalAction = async action => {
    if (busy || !active.current || (action && !canManage)) return;
    setBusy(true);
    setError("");
    try {
      const result = await action?.();
      if (!active.current) return;
      if (result) {
        if (result.groupId !== groupId) throw new Error("群已切换，请刷新后核对。");
        select(result.id);
        setCreating(false);
      }
    } catch (reason) {
      if (active.current) setError(String(reason));
    } finally {
      if (active.current) {
        await Promise.all([refresh(), versionsForGroup()]);
        setBusy(false);
      }
    }
  };

  const title = project ? "项目目标" : "历史目标";
  const canCreate = open && canManage && !feed.error;
  return (
    <PageShell role="region" aria-label={title} className="goal-workspace">
      <PageHeader title={title}
        description={group.archived ? "本群已归档，仅可查看目标历史。" : open ? "由管理员 Agent 推进，每群同时执行一个目标。" : "仅保留历史记录，管理者可终止尚未结束的目标。"}
        actions={<>
          <UiButton disabled={busy} onClick={() => void act()}>刷新目标</UiButton>
          {canCreate && !creating && <UiButton variant="primary" disabled={busy || !feed.loaded}
            onClick={() => { setError(""); setCreating(true); }}>新建目标</UiButton>}
        </>} />
      {(error || feed.error) && <p className="goal-error" role="alert">{error || feed.error}</p>}
      {versionError && <p className="goal-error" role="alert">暂时无法核对版本。{canCreate && "仍可创建独立目标，"}请刷新后重试。</p>}
      {!feed.loaded ? <p role="status">正在读取目标…</p> : (
        <div className="goal-layout">
          <aside className="goal-library" aria-label="目标列表">
            <h2>全部目标 · {items.length}</h2>
            {items.map(goal => (
              <button type="button" disabled={busy} key={goal.id} aria-current={!creating && selected?.id === goal.id}
                onClick={() => { setCreating(false); setError(""); select(goal.id); }}>
                <span>{goal.objective}</span>
                <small>{open && pendingChange(goal) && "待确认调整 · "}{GOAL_STATUS_LABEL[goal.status]} · {goal.rounds.length} 轮 · 创建于 {formatTime(goal.createdAt)}</small>
              </button>
            ))}
          </aside>
          {open && canManage && creating
            ? <CreateGoal groupId={groupId} versions={versions} busy={busy || !!feed.error} act={act} cancel={() => setCreating(false)} />
            : selected ? <GoalDetail key={selected.id} goal={selected} members={members} project={open} versions={versions}
              canManage={canManage} busy={busy} act={act} occupied={items.some(g => g.id !== selected.id && occupiesSlot(g))} />
            : !feed.error && <PageSection title="这个群还没有目标">
              {!group.archived && <p>{canCreate ? "创建草稿，核对设置后再启动。" : "请联系群创建者或平台管理员。"}</p>}
            </PageSection>}
        </div>
      )}
    </PageShell>
  );
}

function CreateGoal({ groupId, versions, busy, act, cancel }: {
  groupId: string; versions?: GoalVersions; busy: boolean; act: GoalAction; cancel: () => void;
}) {
  const [objective, setObjective] = useState("");
  const [versionId, bind] = useState<string>();
  const [autoAdvance, setAuto] = useState(false);
  const [requireApprovalEachRound, setApproval] = useState(false);
  const version = versions?.current;
  const stale = !!versionId && versionId !== version?.id;
  const length = Array.from(objective.trim()).length;
  const valid = length > 0 && length <= 2000 && !stale;
  return (
    <PageSection title="新建目标" description="创建后先保存为草稿，不会调用模型。">
      <form className="goal-stack" onSubmit={event => {
        event.preventDefault();
        if (!valid || busy) return;
        void act(() => api.createGoal({
          groupId, objective: objective.trim(), autoAdvance, requireApprovalEachRound,
          ...(versionId ? { versionId } : {}),
          budget: { maxRounds: 0, maxWallTimeMs: 0, maxTokens: 0, maxNoProgressRounds: 0, maxConsecutiveFailures: 0 },
        }));
      }}>
        <FormField label="目标内容" hint={`已填写 ${length} / 2000 字。写清期望结果和可核验的标准。`}>
          <textarea rows={4} required disabled={busy} value={objective} onChange={event => setObjective(event.target.value)} />
        </FormField>
        <div>
          <label className="goal-option">
            <input type="checkbox" checked={!!versionId} disabled={busy || (!version && !versionId)}
              onChange={event => bind(event.target.checked ? version?.id : undefined)} />
            绑定当前版本
          </label>
          <p className="goal-secondary">{stale ? "原选择已失效，请重新选择。" :
            versionId ? `绑定版本 · ${version?.name}` :
            version ? `独立目标，可选择绑定 ${version.name}` : "独立目标，当前没有可绑定的版本。"}</p>
        </div>
        <label className="goal-option">
          <input type="checkbox" checked={requireApprovalEachRound} disabled={busy}
            onChange={event => setApproval(event.target.checked)} />逐轮确认
        </label>
        <AutoAdvance enabled={autoAdvance} onChange={setAuto} disabled={busy} />
        <ButtonGroup>
          <UiButton type="button" disabled={busy} onClick={cancel}>取消</UiButton>
          <UiButton type="submit" variant="primary" disabled={busy || !valid}>创建草稿</UiButton>
        </ButtonGroup>
      </form>
    </PageSection>
  );
}
