import { createContext } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { CliPresence } from "../api-web";

export const DesktopUsername = createContext<string | null>(null);

export type Startup =
  | { step: "admin" }
  | { step: "environment"; username: string }
  | { step: "ready"; username: string | null };

export type DesktopEnvironment = { nodePath: string | null; clis: CliPresence[] };

export const desktopSetup = {
  startup: () => invoke<Startup>("desktop_startup"),
  create: (username: string, password: string) => invoke<Startup>("create_desktop_admin", { username, password }),
  detect: () => invoke<DesktopEnvironment>("desktop_environment"),
  finish: () => invoke<Startup>("finish_desktop_setup"),
};
