import { createContext, useContext, useMemo, type ReactNode } from "react";
import { UiButton } from "../components/ui";
import "./versionOwnership.css";

type Scope = {
  bindings?: Record<string, string>;
  names?: ReadonlyMap<string, string>;
};

const Versions = createContext<Scope>({});

export function VersionScope({ bindings, names, children }: Scope & { children: ReactNode }) {
  const value = useMemo(() => ({ bindings, names }), [bindings, names]);
  return <Versions.Provider value={value}>{children}</Versions.Provider>;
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
