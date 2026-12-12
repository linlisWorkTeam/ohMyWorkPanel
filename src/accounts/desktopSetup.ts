import { createContext } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { CliPresence } from "../api-web";

export const DesktopUsername = createContext<string | null>(null);

export type Startup =
  | { step: "admin" }
  | { step: "environment"; username: string }
  | { step: "ready"; username: string | null };

export type DesktopEnvironment = { nodePath: string | null; clis: CliPresence[] };

export type ConfigPreview = {
  token: string;
  changes: { label: string; model: string | null; replacesKey: boolean }[];
};

export const desktopSetup = {
  install: (cli: string) => invoke<void>("desktop_install_cli", { cli }),
  preview: (raw: string) => invoke<ConfigPreview>("desktop_preview_config", { raw }),
  confirm: (token: string) => invoke<void>("desktop_confirm_config", { token }),
  cancel: () => invoke<void>("desktop_cancel_config"),
  startup: () => invoke<Startup>("desktop_startup"),
  create: (username: string, password: string) => invoke<Startup>("create_desktop_admin", { username, password }),
  detect: () => invoke<DesktopEnvironment>("desktop_environment"),
  finish: () => invoke<Startup>("finish_desktop_setup"),
};
