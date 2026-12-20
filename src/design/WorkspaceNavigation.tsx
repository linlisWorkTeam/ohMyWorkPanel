import { useEffect, useRef, useState } from "react";
import { version } from "../../package.json";
import { Divider, Icon, IconButton, ProductMark } from "../components/ui";
import { ArchiveControl } from "../groups/ArchiveControl";
import { GroupAvatar } from "../groups/GroupProfileSettings";
import { useTheme } from "../theme";
import type { Group } from "../types";
import type { PreviewWorkbenchProps } from "./PreviewWorkbench";

type Props = Pick<PreviewWorkbenchProps,
  "sidebar" | "groups" | "archived" | "onArchive" | "isAdmin" | "onView" | "notificationCenter" |
  "onSelectGroup" | "onCreateGroup" | "onOpenSettings" | "connected" | "view"> & {
    account: string;
    group: Group | null;
    open: boolean;
    blocked: boolean;
    close: () => void;
    searchFocus: number;
    preview: () => void;
  };

export function WorkspaceNavigation(props: Props) {
  const { sidebar, group, view, isAdmin, onView, onOpenSettings, account, close, open } = props;
  const { light, setTheme } = useTheme();
  const [search, setSearch] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  const [showArchived, setShowArchived] = useState(!!group?.archived);
  const collapsed = sidebar?.leftMode === "rail";
  useEffect(() => {
    if (group?.archived) setShowArchived(true);
  }, [group?.id, group?.archived]);
  useEffect(() => {
    if (props.searchFocus) searchRef.current?.focus();
  }, [props.searchFocus]);

  const matches = (g: Group) => g.name.toLowerCase().includes(search.trim().toLowerCase());
  const groups = props.groups.filter(g => !g.archived && matches(g));
  const archived = props.archived.filter(matches);
  const groupRow = (g: Group) => {
    const active = g.id === group?.id;
    return <div className="group-entry" key={g.id}>
      <button type="button" data-group-id={g.id} className={`group${active ? " active" : ""}`}
        title={g.name} aria-current={active ? "true" : undefined}
        onClick={() => { props.onSelectGroup(g); close(); }}>
        <span className="groupIcon"><GroupAvatar group={g} fallback={<Icon name={g.groupKind === "chat" ? "chat" : "folder"} />} /></span>
        <span className="groupName">{g.name}</span>
        {(g.unreadCount ?? 0) > 0 && <em aria-label={g.unreadCount + " 条未读"}>{g.unreadCount}</em>}
      </button>
      <ArchiveControl group={g} onArchive={props.onArchive && (updated => {
        if (updated.archived) setShowArchived(true);
        props.onArchive?.(updated);
      })} />
    </div>;
  };
  const mode = light ? "切换深色主题" : "切换浅色主题";
  return <>
    <nav className="rail" aria-label="工作台导航" inert={props.blocked || open}>
      <div className="logo" aria-label="ohMyWorkPanel">
        <ProductMark />
      </div>
      {sidebar && <IconButton icon="panels" className="railItem group-toggle"
        label={collapsed ? "展开群列表" : "收起群列表"} aria-expanded={!collapsed} onClick={sidebar.toggleLeft} />}
      <IconButton icon="workspace" className="railItem" aria-pressed={view === "chat"} label="工作台" onClick={() => onView("chat")} />
      {isAdmin && <>
        <IconButton icon="agents" className="railItem" label="Agent 环境" aria-pressed={view === "agent-config"} onClick={() => onView("agent-config")} />
        <IconButton icon="monitor" className="railItem" label="平台日志" title="可观测" aria-pressed={view === "observability"} onClick={() => onView("observability")} />
      </>}
      <div className="railBottom">
        <IconButton icon="phone" className="railItem" id="mobilePreview" label="手机预览" onClick={props.preview} />
        <IconButton icon={light ? "moon" : "sun"} className="railItem" label={mode} onClick={() => setTheme(light ? "dark" : "light")} />
        <IconButton icon="settings" className="railItem" aria-pressed={view === "settings"} label="设置" onClick={onOpenSettings} />
      </div>
    </nav>
    <aside className={`sidebar${open ? " open" : ""}`} inert={props.blocked}
      role={open ? "dialog" : undefined} aria-modal={open || undefined} aria-label="群列表">
      <div className="workspaceBrand">ohMyWorkPanel
        <IconButton icon="close" className="mobileOnly close-groups" label="关闭群列表" onClick={close} />
      </div>
      <label className="search">
        <Icon name="search" size={16} />
        <input ref={searchRef} aria-label="查找群组" placeholder="查找群组" value={search} onChange={e => setSearch(e.target.value)} />
        {search ? <IconButton label="清空搜索" icon="close" onClick={() => { setSearch(""); searchRef.current?.focus(); }} />
          : <kbd>{typeof navigator !== "undefined" && /Mac/.test(navigator.platform) ? "⌘ K" : "Ctrl K"}</kbd>}
      </label>
      <div className="sideHeading">
        我的群组 {isAdmin && <IconButton label="创建群" icon="plus" onClick={props.onCreateGroup} />}
      </div>
      <div className="groupList">
        {groups.map(groupRow)}
        {archived.length > 0 && <>
          <button type="button" className="archived-toggle" aria-label="已归档" aria-expanded={showArchived}
            onClick={() => setShowArchived(value => !value)}>
            <Icon name="right" size={15} />已归档（{archived.length}）
          </button>
          {showArchived && archived.map(groupRow)}
        </>}
        {!groups.length && !archived.length && <p className="searchEmpty" role="status">
          {search.trim() ? "没有匹配的群组" : "暂无群组"}
        </p>}
      </div>
      <div className="workspaceLinks">
        {props.notificationCenter}
        {isAdmin && <>
          <button type="button" className="sideLink" aria-pressed={view === "agent-config"}
            onClick={() => { close(); onView("agent-config"); }}><Icon name="agents" />Agent 环境</button>
          <button type="button" className="sideLink" aria-pressed={view === "observability"}
            onClick={() => { close(); onView("observability"); }}><Icon name="monitor" />平台日志</button>
        </>}
      </div>
      <div className="sidebarFooter">
        <div className="server" data-connected={props.connected}>
          {props.connected === null ? "本地模式" : <><span className="dot" />{props.connected ? "已连接" : "连接中"}</>}
          <small>v{version}</small>
        </div>
        <div className="profile">
          <div className="avatar you">{Array.from(account)[0]}</div>
          <div title={account}>{account}<small>{isAdmin ? "平台管理员" : "群成员"}</small></div>
          <IconButton icon="settings" label="设置" title="个人设置" onClick={() => { close(); onOpenSettings(); }} />
        </div>
      </div>
      {sidebar && !collapsed && <Divider {...sidebar.leftDivider} />}
    </aside>
  </>;
}
