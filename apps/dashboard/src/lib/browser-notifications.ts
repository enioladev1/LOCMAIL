/**
 * Notifications through the browser's Notification API. The engine composes the
 * text (applying the privacy settings); this decides whether to show it here.
 * The desktop app shows native notifications from its Rust side instead.
 */
import type { EngineNotification } from "@/lib/api/types"
import { isDesktop } from "@/lib/platform"
import { readStored, writeStored } from "@/lib/storage"

const ENABLED_KEY = "locmail.browser-notifications"

export const notificationsSupported = () => !isDesktop && "Notification" in window

export const browserNotificationsEnabled = () =>
  notificationsSupported() &&
  Notification.permission === "granted" &&
  readStored(ENABLED_KEY) === "on"

/**
 * Turns notifications on, asking for permission if needed. Must be called from
 * a user gesture. Returns the resulting permission.
 */
export async function enableBrowserNotifications(): Promise<NotificationPermission> {
  const permission =
    Notification.permission === "default"
      ? await Notification.requestPermission()
      : Notification.permission
  writeStored(ENABLED_KEY, permission === "granted" ? "on" : null)
  return permission
}

export function disableBrowserNotifications(): void {
  writeStored(ENABLED_KEY, null)
}

/** Whether the user is looking at something else. */
export const dashboardInactive = () => document.hidden || !document.hasFocus()

export function showBrowserNotification(
  notification: EngineNotification,
  open: (emailId: string | null) => void
): void {
  if (!browserNotificationsEnabled() || !dashboardInactive()) return
  try {
    const shown = new Notification(notification.title, {
      body: notification.body,
      icon: "/favicon.svg",
      // Identical in every tab, so the browser shows it once.
      tag: notification.id,
      silent: !notification.sound,
    })
    shown.onclick = () => {
      window.focus()
      open(notification.emailId ?? null)
      shown.close()
    }
  } catch (error) {
    // Some mobile browsers only allow notifications from a service worker.
    console.warn("This browser could not show a notification.", error)
  }
}
