import { Divider, type DividerProps } from "../components/ui/Divider";
import type { ReactNode } from "react";

export function Shell({
  leftDivider,
  leftOpen,
  onToggleLeft,
  onOpenSettings,
  showAgentConfig,
  onOpenAgentConfig,
  showObservability,
  onOpenObservability,
  brand,
  groups,
  footer,
  header,
  nav,
  wave,
  chat,
  composer,
  right,
}: {
  leftDivider?: DividerProps;
  leftOpen: boolean;
  onToggleLeft: () => void;
  onOpenSettings: () => void;
  showAgentConfig: boolean;
  onOpenAgentConfig: () => void;
  showObservability?: boolean;
  onOpenObservability?: () => void;
  brand: ReactNode;
  groups: ReactNode;
  footer: ReactNode;
  header: ReactNode;
  nav?: ReactNode;
  wave: ReactNode;
  chat: ReactNode;
  composer: ReactNode;
  right: ReactNode;
}) {
  return (
    <div className={`wp-shell${leftOpen ? " is-left-open" : ""}`}>
      <nav className="wp-rail" aria-label="控制轨">
        <span className="wp-rail-logo">L</span>
        <button type="button" className="wp-rail-btn" title={leftOpen ? "收起群列表" : "展开群列表"} aria-expanded={leftOpen} onClick={onToggleLeft}>◉</button>
        <button type="button" className="wp-rail-btn" title="设置" onClick={onOpenSettings}>◎</button>
        {showAgentConfig && (
          <button type="button" className="wp-rail-btn" title="Agent 配置" onClick={onOpenAgentConfig}>◇</button>
        )}
        {showObservability && (
          <button type="button" className="wp-rail-btn" title="可观测（日志/经验/指标/运维）" onClick={onOpenObservability}>▤</button>
        )}
      </nav>
      <aside className="wp-left">
        {brand}
        {groups}
        {footer}
        {leftOpen && leftDivider && <Divider {...leftDivider} />}
      </aside>
      <section className="wp-mid">
        <header className="wp-head">{header}</header>
        {nav}
        {wave && <div className="wp-wave">{wave}</div>}
        {chat}
        {composer}
      </section>
      <aside className="wp-right">{right}</aside>
    </div>
  );
}
