import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

import {
  disableBrowserNotifications,
  enableBrowserNotifications,
  showBrowserNotification,
} from "./browser-notifications"
import { smtpSnippets, PASSWORD_PLACEHOLDER } from "./smtp-snippets"

const shown: { title: string; options?: NotificationOptions }[] = []
let permission: NotificationPermission = "default"

class FakeNotification {
  onclick: (() => void) | null = null
  static get permission() {
    return permission
  }
  static async requestPermission() {
    permission = "granted"
    return permission
  }
  constructor(title: string, options?: NotificationOptions) {
    shown.push({ title, options })
  }
  close() {}
}

const notification = {
  id: "n1",
  title: "Ann",
  body: "Hello",
  sound: false,
  desktop: true,
  count: 1,
}

beforeEach(() => {
  shown.length = 0
  permission = "default"
  vi.stubGlobal("Notification", FakeNotification)
})

afterEach(() => {
  disableBrowserNotifications()
  vi.unstubAllGlobals()
})

describe("browser notifications", () => {
  it("stays silent until the user opts in", () => {
    vi.spyOn(document, "hasFocus").mockReturnValue(false)
    showBrowserNotification(notification, () => {})
    expect(shown).toHaveLength(0)
  })

  it("notifies only while the dashboard is in the background", async () => {
    await expect(enableBrowserNotifications()).resolves.toBe("granted")
    const focus = vi.spyOn(document, "hasFocus").mockReturnValue(true)
    showBrowserNotification(notification, () => {})
    expect(shown).toHaveLength(0)

    focus.mockReturnValue(false)
    showBrowserNotification(notification, () => {})
    expect(shown).toEqual([
      {
        title: "Ann",
        options: expect.objectContaining({ body: "Hello", silent: true, tag: "n1" }),
      },
    ])
  })
})

describe("smtpSnippets", () => {
  const connection = { host: "127.0.0.1", port: 1025, username: "lm_user" }

  it("matches the documented environment variables", () => {
    const env = smtpSnippets({ ...connection, password: "pw" })[0]!
    expect(env.code).toBe(
      "MAIL_HOST=127.0.0.1\nMAIL_PORT=1025\nMAIL_USERNAME=lm_user\nMAIL_PASSWORD=pw\nMAIL_ENCRYPTION=null"
    )
  })

  it("uses a placeholder when the password is no longer available", () => {
    for (const snippet of smtpSnippets(connection)) {
      expect(snippet.code).toContain(PASSWORD_PLACEHOLDER)
      expect(snippet.code).toContain("lm_user")
    }
  })
})
