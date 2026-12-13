import {
  createContext,
  useContext,
  useEffect,
  useState,
  type ReactNode,
} from "react";

import { parseReading, type Reading } from "./settings/reading";
import { readAppearance } from "./settings/appearance";

export type ThemeId = ReturnType<typeof readAppearance>;

export const THEMES = [
  { id: "light", name: "浅色", blurb: "始终使用浅色背景" },
  { id: "dark", name: "深色", blurb: "始终使用深色背景" },
  { id: "system", name: "跟随系统", blurb: "随设备外观自动切换" },
] as const;

const STORAGE_KEY = "ohmyworkpanel_theme";

type ThemeContextValue = {
  theme: ThemeId;
  light: boolean;
  reading: Reading;
  setReading: (next: Reading) => void;
  setTheme: (id: ThemeId) => void;
};

const ThemeContext = createContext<ThemeContextValue | null>(null);

function readStoredTheme(): ThemeId {
  try {
    return readAppearance(localStorage.getItem(STORAGE_KEY));
  } catch {
    return "system";
  }
}

function darkMedia() {
  return typeof window !== "undefined" ? window.matchMedia?.("(prefers-color-scheme: dark)") : undefined;
}

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [reading, setReading] = useState(() => {
    try {
      return parseReading(localStorage.getItem("ohmyworkpanel_reading"));
    } catch {
      return parseReading(null);
    }
  });
  useEffect(() => {
    document.documentElement.dataset.reading = reading.size;
    document.documentElement.dataset.density = reading.density;
    try {
      localStorage.setItem("ohmyworkpanel_reading", JSON.stringify(reading));
    } catch {
      // Storage may be unavailable in a private browser window.
    }
  }, [reading]);

  const [theme, setTheme] = useState<ThemeId>(readStoredTheme);
  const [dark, setDark] = useState(() => darkMedia()?.matches ?? false);
  const light = theme === "light" || (theme === "system" && !dark);

  useEffect(() => {
    const media = darkMedia();
    if (!media) return;
    const sync = () => setDark(media.matches);
    media.addEventListener("change", sync);
    sync();
    return () => media.removeEventListener("change", sync);
  }, []);

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = light ? "atlas" : "noir";
    root.style.colorScheme = light ? "light" : "dark";
    try {
      localStorage.setItem(STORAGE_KEY, theme);
    } catch {
      // The choice still works until the current window is closed.
    }
    const bg = getComputedStyle(root).getPropertyValue("--bg-app").trim();
    if (bg) document.querySelector('meta[name="theme-color"]')?.setAttribute("content", bg);
  }, [theme, light]);

  return (
    <ThemeContext.Provider value={{ theme, setTheme, light, reading, setReading }}>
      {children}
    </ThemeContext.Provider>
  );
}

export function useTheme() {
  const ctx = useContext(ThemeContext);
  if (!ctx) throw new Error("useTheme must be used within ThemeProvider");
  return ctx;
}

export function Brand({ compact = false }: { compact?: boolean }) {
  return (
    <div className={`brand ${compact ? "compact" : ""}`}>
      <span className="brand-mark" aria-hidden>
        <span className="brand-mark-core" />
      </span>
      <span className="brand-text">
        <span className="brand-ohmy">ohMy</span>
        <span className="brand-ohmyworkpanel">ohMyWorkPanel</span>
      </span>
    </div>
  );
}

/** Appearance choices for 设置 · 外观. */
export function ThemeSwitcher() {
  const { theme, setTheme } = useTheme();
  return (
    <div className="wp-stage" role="group" aria-label="切换界面主题">
      {THEMES.map((item) => (
        <button
          key={item.id}
          type="button"
          className={`wp-theme-card${item.id === theme ? " on" : ""}`}
          aria-pressed={item.id === theme}
          onClick={() => setTheme(item.id)}
        >
          <b>{item.name}</b>
        </button>
      ))}
    </div>
  );
}

/** Header 🎨 popover — compact 2-up grid matching docs/ui-demo.html */
export function HeaderThemePop({
  open,
  onPick,
}: {
  open: boolean;
  onPick: () => void;
}) {
  const { theme, setTheme } = useTheme();
  if (!open) return null;
  return (
    <div className="header-pop theme-pop" role="listbox" aria-label="外观主题">
      <div className="header-theme-grid">
        {THEMES.map((item) => (
          <button
            key={item.id}
            type="button"
            className={`ht-card ${item.id === theme ? "active" : ""}`}
            aria-selected={item.id === theme}
            onClick={() => {
              setTheme(item.id);
              onPick();
            }}
          >
            <b>{item.name}</b>
            <small>{item.blurb}</small>
          </button>
        ))}
      </div>
    </div>
  );
}
