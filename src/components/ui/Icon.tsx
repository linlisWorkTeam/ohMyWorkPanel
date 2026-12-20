import type { ButtonHTMLAttributes } from "react";

// All paths use a 24 × 24 view box. Buttons own the accessible name.
const paths = {
  workspace: "M3 4h7v7H3zM14 4h7v4h-7zM14 12h7v8h-7zM3 15h7v5H3z",
  panels: "M4 4h16a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1ZM9 4v16",
  agents: "M6 7h12a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3v-7a3 3 0 0 1 3-3ZM12 7V3H9M8 12v3m8-3v3",
  monitor: "M2 12h5l3-8 4 16 3-8h5",
  sun: "M17 12a5 5 0 1 1-10 0 5 5 0 0 1 10 0ZM12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5",
  moon: "M21 14A9.2 9.2 0 0 1 10 3a9.3 9.3 0 1 0 11 11Z",
  settings: "M15.2 12a3.2 3.2 0 1 1-6.4 0 3.2 3.2 0 0 1 6.4 0ZM10 2h4l.7 2.7 2.2 1.2 2.6-.6 2 3.5-1.9 2v2.4l1.9 2-2 3.5-2.6-.6-2.2 1.2L14 22h-4l-.7-2.7-2.2-1.2-2.6.6-2-3.5 1.9-2v-2.4l-1.9-2 2-3.5 2.6.6 2.2-1.2Z",
  phone: "M7 2h10a1 1 0 0 1 1 1v18a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1Zm4 17h2",
  plus: "M5 12h14M12 5v14",
  close: "m6 6 12 12M6 18 18 6",
  menu: "M3 5h18M3 12h18M3 19h18",
  search: "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0ZM15 15l6 6",
  folder: "M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2ZM3 10h18",
  chat: "M3 8a4 4 0 0 1 4-4h10a4 4 0 0 1 4 4v6a4 4 0 0 1-4 4H9l-5 3v-5a4 4 0 0 1-1-2ZM8 10h8m-8 4h5",
  box: "m12 2 9 5v10l-9 5-9-5V7Zm0 20V12L3 7m9 5 9-5M7.5 4.5l9 5",
  target: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Zm-5 0a4 4 0 1 1-8 0 4 4 0 1 1 8 0Z",
  book: "M12 6Q8 3 3 5v14q5-2 9 1 4-3 9-1V5q-5-2-9 1v14",
  scene: "M3 5h18v13H3zM8 21h8m-4-3v3M3 15l5-5 4 4 3-3 6 5",
  users: "M14 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0ZM3 20v-1a5 5 0 0 1 5-5h4a5 5 0 0 1 5 5v1M17 5a3.5 3.5 0 0 1 0 7m2 3q3 1 3 5",
  notice: "M3 9v6h4l13 4V5L7 9ZM7 9v6l2 6h3l-1-5",
  more: "M5 12h.1m6.9 0h.1m6.9 0h.1",
  bell: "M5 10a7 7 0 1 1 14 0v4l2 3H3l2-3Zm5 10q2 2 4 0",
  copy: "M9 9h12v12H9ZM15 6V3H3v12h3",
  reply: "M10 5 3 12l7 7v-5q8-1 11 5c0-6-2-10-11-10Z",
  up: "M12 20V4M5 11l7-7 7 7",
  down: "M12 4v16m-7-7 7 7 7-7",
  back: "M20 12H4m7-7-7 7 7 7",
  right: "m9 6 6 6-6 6",
  check: "m5 12 4 4L19 6",
  warning: "M12 3 2 20h20ZM12 9v5m0 3h.01",
  archive: "M3 4h18v5H3ZM5 9v11h14V9m-9 4h4",
  restore: "M4 4v6h6M4 10a8 8 0 1 1 2 8",
};

export type IconName = keyof typeof paths;

export function Icon({ name, size = 18 }: { name: IconName; size?: number }) {
  return <svg aria-hidden="true" focusable="false" width={size} height={size} viewBox="0 0 24 24"
    fill="none" stroke="currentColor" strokeWidth={name === "more" ? 3.5 : 1.8}
    strokeLinecap="round" strokeLinejoin="round"><path d={paths[name]} /></svg>;
}

type IconButtonProps = Omit<ButtonHTMLAttributes<HTMLButtonElement>, "children"> & {
  icon: IconName;
  label: string;
};

export function IconButton({ icon, label, className = "", ...props }: IconButtonProps) {
  return <button type="button" className={`ui-icon-button ${className}`} aria-label={label} title={label} {...props}>
    <Icon name={icon} />
  </button>;
}
