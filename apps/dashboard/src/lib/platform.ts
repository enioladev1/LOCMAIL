/**
 * The bridge to the desktop shell. The same dashboard runs in a browser (served
 * by the engine) and inside the Tauri application, where a handful of native
 * commands are available. Nothing else in the app talks to Tauri directly.
 */
import { invoke, isTauri } from "@tauri-apps/api/core"

export const isDesktop = isTauri()

export interface DesktopConnection {
  baseUrl: string
}

export interface DesktopEngineStatus {
  running: boolean
  managedBy: "cli" | "service" | "desktop" | null
  version: string | null
}

export interface DesktopSettings {
  /** Keep the engine running after the window is closed. */
  backgroundEngine: boolean
  launchAtLogin: boolean
  /** Start without showing the window. */
  startHidden: boolean
}

export const desktop = {
  connect: () => invoke<DesktopConnection>("engine_connect"),
  status: () => invoke<DesktopEngineStatus>("engine_status"),
  start: () => invoke<void>("engine_start"),
  stop: () => invoke<void>("engine_stop"),
  settings: () => invoke<DesktopSettings>("desktop_settings"),
  saveSettings: (settings: DesktopSettings) =>
    invoke<DesktopSettings>("save_desktop_settings", { settings }),
  /** Opens an `http`, `https` or `mailto` link in the system's handler. */
  openExternal: (url: string) => invoke<void>("open_external", { url }),
}
