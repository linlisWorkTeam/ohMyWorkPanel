import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, requiresAuth } from "../api";
import { Icon } from "../components/ui";
import type { DirListing } from "../types";

interface Props {
  value: string;
  onChange: (path: string) => void;
  onBrowse?: () => void;
  onError?: (msg: string) => void;
  /** 允许相对路径（按群工作区解析）；为 true 时只对绝对路径做目录浏览。 */
  allowRelative?: boolean;
}

/** 粗判绝对路径：Windows 盘符 / UNC，或 Unix 根路径。 */
function looksAbsolute(path: string): boolean {
  const p = path.trim();
  if (p.startsWith("/")) return true;
  if (p.charCodeAt(0) === 92 && p.charCodeAt(1) === 92) return true; // UNC (two backslashes)
  const isLetter = /[A-Za-z]/.test(p[0] ?? "");
  const sep = p.charCodeAt(2);
  return isLetter && p[1] === ":" && (sep === 92 || p[2] === "/");
}

type Crumb = { label: string; path: string };

/** 按平台切 crumb：Windows 用 `\`、Linux 用 `/`；均带根节点。 */
function platformCrumbs(path: string | undefined): Crumb[] {
  const current = path ?? "";
  const parts = current.split(/[/\\]/).filter(Boolean);
  if (parts.length === 0) return [];
  const win = /^[A-Za-z]:$/.test(parts[0]);
  const crumbs: Crumb[] = [];
  if (win) {
    crumbs.push({ label: `${parts[0]}\\`, path: `${parts[0]}\\` });
    for (let i = 1; i < parts.length; i++) {
      crumbs.push({ label: parts[i], path: `${parts.slice(0, i + 1).join("\\")}\\` });
    }
  } else {
    crumbs.push({ label: "/", path: "/" });
    for (let i = 0; i < parts.length; i++) {
      crumbs.push({ label: parts[i], path: `/${parts.slice(0, i + 1).join("/")}` });
    }
  }
  return crumbs;
}

export function selectable(path: string) {
  return looksAbsolute(path) && !/^(?:[A-Za-z]:)?[\\/]+$/.test(path);
}

const isWindows = typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);

export function ServerPathPicker({ value, onChange, onBrowse, onError, allowRelative = false }: Props) {
  const [listing, setListing] = useState<DirListing | null>(null);
  const [loading, setLoading] = useState(false);
  const [manual, setManual] = useState(value);
  const [newFolder, setNewFolder] = useState("");
  const [creating, setCreating] = useState(false);

  const request = useRef(0);

  async function load(path: string, select = false) {
    const id = ++request.current;
    setLoading(true);
    onBrowse?.();
    try {
      const result = await api.listServerDir(path || "/");
      if (id !== request.current) return;
      setListing(result);
      setManual(result.path);
      if (select && selectable(result.path)) onChange(result.path);
    } catch (e: unknown) {
      if (id === request.current) onError?.(e instanceof Error ? e.message : String(e));
    } finally {
      if (id === request.current) setLoading(false);
    }
  }

  function openManual() {
    const next = manual.trim();
    if (!looksAbsolute(next)) {
      if (allowRelative && next) onChange(next);
      else onError?.("请输入工作目录的绝对路径。");
      return;
    }
    void load(next, true);
  }

  useEffect(() => {
    if (!allowRelative || looksAbsolute(value)) void load(value || "/");
    return () => { request.current++; };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- initial browse only

  const crumbs = platformCrumbs(listing?.path);

  const pickNativeDir = async () => {
    const id = request.current;
    try {
      const picked = await open({ directory: true, multiple: false, title: "选择本机工作目录" });
      if (id !== request.current) return;
      if (typeof picked === "string" && picked.trim()) {
        void load(picked.trim(), true);
      }
    } catch {
      onError?.("无法打开系统目录选择器，请手动填写绝对路径。");
    }
  };

  const createFolder = async () => {
    const parent = (listing?.path ?? manual).trim();
    const name = newFolder.trim();
    if (!parent || parent === "/") {
      onError?.("请先进入一个已有目录，再在其下新建文件夹。");
      return;
    }
    if (!name) {
      onError?.("请输入文件夹名称。");
      return;
    }
    const id = ++request.current;
    setCreating(true);
    onBrowse?.();
    try {
      const { path } = await api.createServerDir(parent, name);
      if (request.current !== id) return;
      setNewFolder("");
      await load(path, true);
    } catch (e: unknown) {
      if (id === request.current) onError?.(e instanceof Error ? e.message : String(e));
    } finally {
      setCreating(false);
    }
  };

  return (
    <div className="server-path-picker">
      <div className="path-input">
        <input
          value={manual}
          aria-label={allowRelative ? "Agent 工作目录" : "工作目录绝对路径"}
          onChange={event => {
            // Editing invalidates both the current selection and outstanding directory reads.
            request.current++;
            setLoading(false);
            setManual(event.target.value);
            setListing(null);
            onBrowse?.();
          }}
          onKeyDown={event => {
            if (event.key === "Enter" && !event.nativeEvent.isComposing) {
              event.preventDefault();
              openManual();
            }
          }}
          placeholder={!requiresAuth && isWindows ? "本机绝对路径，例如 D:\\workspace\\ohMyWorkPanel" : "绝对路径，例如 /workspace/project"}
          required
        />
        {!requiresAuth && <button type="button" className="pm-btn sm" onClick={pickNativeDir} title="通过系统对话框选择本机目录">
          本机选择…
        </button>}
        <button type="button" onClick={openManual} disabled={loading}>打开</button>
      </div>
      <div className="path-crumbs">
        {crumbs.map((c, i) => (
          <button key={i} type="button" className="crumb" onClick={() => void load(c.path)}>
            {c.label}
          </button>
        ))}
        {loading && <span className="path-loading">加载中…</span>}
      </div>
      <div className="path-entries">
        {listing?.parent != null && (
          <button type="button" className="path-entry up" onClick={() => void load(listing.parent!)}>
            .. 上级
          </button>
        )}
        {listing?.entries.filter((e) => e.isDir).map((entry) => (
          <button
            key={entry.path}
            type="button"
            className="path-entry"
            onClick={() => void load(entry.path)}
            onDoubleClick={() => void load(entry.path, true)}
          >
            <Icon name="folder" size={16} /> {entry.name}
          </button>
        ))}
      </div>
      <div className="path-mkdir">
        <input
          value={newFolder}
          onChange={(e) => setNewFolder(e.target.value)}
          placeholder="新建文件夹名称"
          aria-label="新建文件夹名称"
          onKeyDown={event => {
            if (event.key === "Enter" && !event.nativeEvent.isComposing) {
              event.preventDefault();
              if (newFolder.trim()) void createFolder();
            }
          }}
          disabled={creating || loading || !listing || !selectable(listing.path)}
          maxLength={200}
        />
        <button
          type="button"
          onClick={() => void createFolder()}
          className="pm-btn sm"
          disabled={creating || loading || !newFolder.trim() || !listing || !selectable(listing.path)}
        >
          {creating ? "创建中…" : "新建文件夹"}
        </button>
      </div>
      <div className="path-confirm">
        <code>{listing?.path ?? manual}</code>
        <button
          type="button"
          className="pm-btn primary sm"
          disabled={loading || creating || !listing || !selectable(listing.path)}
          onClick={() => listing && onChange(listing.path)}
        >
          使用此目录
        </button>
      </div>
      <p className="form-hint">{requiresAuth ? "目录位于服务器上。" : "目录位于本机。"}可浏览后选择目录，也可输入绝对路径后点击「打开」。</p>
    </div>
  );
}
