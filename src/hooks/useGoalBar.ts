import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import type { Group, VersionBoard } from "../types";
import { currentVersion } from "../workflow/versionOwnership";

export type GoalBarState = {
  groupId: string;
  versionNames: Map<string, string>;
  versionName: string;
  waveTitle: string;
  done: number;
  total: number;
  status: string;
  adminInAsk: boolean;
};

function summary(board: VersionBoard, groupId: string): GoalBarState {
  const active = currentVersion(board, groupId);
  const waves = active ? board.waves.filter(w => w.versionId === active.id && w.groupId === groupId) : [];
  const finished = (status: string) => ["done", "completed", "skipped"].includes(status);
  const current = waves.find(w => ["running", "paused"].includes(w.status)) ?? waves.find(w => !finished(w.status));
  return {
    groupId,
    versionNames: new Map(board.versions.filter(v => v.groupId === groupId).map(v => [v.id, v.name])),
    versionName: active?.name ?? (board.conflictVersionIds?.length ? "待选择当前版本" : "暂无活动版本"),
    waveTitle: current?.title || (waves.length ? "Wave 已完成" : "尚无 Wave"),
    done: waves.filter(w => finished(w.status)).length,
    total: waves.length,
    status: current?.status ?? "idle",
    adminInAsk: !!active && active.id === board.askingVersionId,
  };
}

/** Resolve only this group's version names. Switching back from delivery reloads its current version. */
export function useGoalBar(group: Group | undefined, view: string, bindings?: Record<string, string>) {
  const request = useRef<symbol | null>(null);
  const [value, setValue] = useState<GoalBarState | null>(null);
  const id = group?.groupKind !== "chat" ? group?.id : undefined;
  const ids = JSON.stringify([...new Set(Object.values(bindings ?? {}))].sort());
  useEffect(() => {
    if (!id || view === "versions") return;
    const token = Symbol();
    request.current = token;
    api.getVersionBoard(id)
      .then(board => { if (token === request.current) setValue(summary(board, id)); })
      .catch(() => { if (token === request.current) setValue(null); });
    return () => { request.current = null; };
  }, [id, view, ids, group?.archived]);
  // A manual version check from the waiting list supersedes in-flight summaries.
  const acceptBoard = (board: VersionBoard) => {
    if (!id) return;
    request.current = null;
    setValue(summary(board, id));
  };
  return [value?.groupId === id ? value : null, acceptBoard] as const;
}
