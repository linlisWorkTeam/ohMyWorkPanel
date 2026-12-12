import { createContext, useContext, useMemo, useState, type ReactNode } from "react";
import { UiButton } from "../components/ui";
import type { TaskRun } from "../types";
import type { RoadmapEdit } from "./roadmapReview";
import "./versionOwnership.css";

type Scope = {
  bindings?: Record<string, string>;
  names?: ReadonlyMap<string, string>;
};

const Versions = createContext<Scope>({});

// User edits stay in memory for this signed-in session, including when
// switching between chat, versions and other groups. Never persist them to disk.
const Roadmaps = createContext<{ edits: Map<string, RoadmapEdit>; activity: string } | null>(null);

export function useRoadmapSession() {
  const session = useContext(Roadmaps);
  if (!session) throw new Error("版本页缺少当前账号会话");
  return session;
}

export function VersionScope({ bindings, names, runs, children }: Scope & { runs?: TaskRun[]; children: ReactNode }) {
  const [edits] = useState(() => new Map<string, RoadmapEdit>());
  const activity = useMemo(() => JSON.stringify(runs?.map(r => [r.id, r.status, r.reviewStatus]) ?? []), [runs]);
  const value = useMemo(() => ({ bindings, names }), [bindings, names]);
  return <Versions.Provider value={value}>
    <Roadmaps.Provider value={{ edits, activity }}>{children}</Roadmaps.Provider>
  </Versions.Provider>;
}

export function RunVersion({ runId }: { runId: string }) {
  const { bindings, names } = useContext(Versions);
  const id = bindings?.[runId];
  const name = id && names?.get(id);
  return name ? <span className="run-version">所属版本 · {name}</span> : null;
}

export function VersionSendNotice({ message, onOpen, onDismiss }: {
  message: string;
  onOpen: () => void;
  onDismiss: () => void;
}) {
  return (
    <div role="alert" className="version-send-notice">
      <span>{message}草稿已保留，请在确认版本后重新发送。</span>
      <UiButton onClick={onOpen}>前往交付</UiButton>
      <UiButton onClick={onDismiss}>关闭</UiButton>
    </div>
  );
}
