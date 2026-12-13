import { useMemo, useState } from "react";
import { RoomEditor, type RoomAccess } from "./RoomEditor";
import { roomDraft, seated } from "./room";
import { SceneDesk } from "./SceneDesk";
import { SceneFlow } from "./SceneFlow";
import type { GroupState } from "../types";
import { PixelScene } from "./PixelScene";
import { UiButton } from "../components/ui/ButtonGroup";
import { sceneActivity } from "./activity";
import { sceneLabels, summarizeScene } from "./sceneModel";
import "./activity.css";

export interface SceneViewProps extends RoomAccess {
  actions?: import("./desk").SceneActions;
  groupId: string;
  state: GroupState;
  onExit: () => void;
  onSelectAgent?: (agentId: string) => void;
  /** 房间种子（由群 id 派生）：决定地板色带分区。 */
  roomSeed?: number;
}

/**
 * 像素场景视图：成员状态来自群快照，座次只影响场景。
 * 进入方式由主壳的 `mainView` 决定；退出即回到聊天，不改变任何业务状态。
 */
export function SceneView({ groupId, state, onExit, onSelectAgent, roomSeed, viewerId, onRefresh, actions }: SceneViewProps) {
  const { members, runs, queue } = state;
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const activity = useMemo(() => sceneActivity(groupId, members, runs, queue), [groupId, members, runs, queue]);
  const agents = seated(activity, roomDraft(activity, state.scene));
  const select = (agentId: string) => {
    setSelectedId(agentId);
    if (!actions) onSelectAgent?.(agentId);
  };
  const summary = summarizeScene(agents);

  return (
    <div className="scene-view">
      <div className="scene-head">
        <h2>Agent 游乐园</h2>
        <div className="scene-hud">
          <span>在场 {summary.total}</span>
          {Object.entries(sceneLabels).map(([state, label]) => {
            const count = summary[state as keyof typeof sceneLabels];
            return count > 0 && <span key={state} data-state={state}>{label} {count}</span>;
          })}
        </div>
        <RoomEditor state={state} agents={activity} viewerId={viewerId} onRefresh={onRefresh} />
        <button type="button" className="scene-exit" onClick={onExit} title="返回聊天">
          返回聊天
        </button>
      </div>
      <SceneDesk state={state} actions={actions} selected={selectedId} select={setSelectedId}
        onProfile={member => onSelectAgent?.(member.id)} />
      <SceneFlow state={state} />
      {agents.length === 0 ? (
        <div className="scene-empty">还没有成员。添加 Agent 后，它们会出现在这里。</div>
      ) : (
        <>
          <PixelScene room={state.scene} agents={agents} selectedId={selectedId} roomSeed={roomSeed} onSelectAgent={select} />
          <div className="scene-actors" role="group" aria-label="成员执行状态">
            {agents.map(agent => (
              <UiButton key={agent.id} data-state={agent.state} aria-pressed={selectedId === agent.id}
                onClick={() => select(agent.id)}>
                <span>{agent.name}</span>
                <strong>{sceneLabels[agent.state]}</strong>
              </UiButton>
            ))}
          </div>
        </>
      )}
    </div>
  );
}
