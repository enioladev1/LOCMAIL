import { useState } from "react"
import { toast } from "sonner"

import { LoadingRows, QueryError } from "@/components/query-state"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Field,
  FieldContent,
  FieldDescription,
  FieldGroup,
  FieldLabel,
  FieldSeparator,
} from "@/components/ui/field"
import { Switch } from "@/components/ui/switch"
import type { NotificationSettings } from "@/lib/api/types"
import {
  browserNotificationsEnabled,
  disableBrowserNotifications,
  enableBrowserNotifications,
  notificationsSupported,
} from "@/lib/browser-notifications"
import { useSettings, useTestNotification, useUpdateSettings } from "@/lib/queries"

function Toggle({
  id,
  label,
  description,
  checked,
  disabled,
  onChange,
}: {
  id: string
  label: string
  description?: string
  checked: boolean
  disabled?: boolean
  onChange: (checked: boolean) => void
}) {
  return (
    <Field orientation="horizontal" data-disabled={disabled || undefined}>
      <FieldContent>
        <FieldLabel htmlFor={id}>{label}</FieldLabel>
        {description && <FieldDescription>{description}</FieldDescription>}
      </FieldContent>
      <Switch id={id} checked={checked} disabled={disabled} onCheckedChange={onChange} />
    </Field>
  )
}

export function NotificationSettingsCard() {
  const settings = useSettings()
  const update = useUpdateSettings()
  const test = useTestNotification()

  const change = (changes: Partial<NotificationSettings>) => {
    if (!settings.data) return
    update.mutate({
      ...settings.data,
      notifications: { ...settings.data.notifications, ...changes },
    })
  }
  const value = settings.data?.notifications

  return (
    <Card>
      <CardHeader>
        <CardTitle>Notifications</CardTitle>
        <CardDescription>
          Composed by the engine, so they arrive even when no dashboard is open.
        </CardDescription>
      </CardHeader>
      <CardContent>
        {settings.isError ? (
          <QueryError error={settings.error} onRetry={() => void settings.refetch()} />
        ) : !value ? (
          <LoadingRows />
        ) : (
          <FieldGroup>
            <Toggle
              id="desktop-notifications"
              label="Desktop notifications"
              description="Native notifications from the engine or the desktop app."
              checked={value.desktopEnabled}
              disabled={update.isPending}
              onChange={(desktopEnabled) => change({ desktopEnabled })}
            />
            <Toggle
              id="notification-sound"
              label="Notification sound"
              checked={value.soundEnabled}
              disabled={update.isPending}
              onChange={(soundEnabled) => change({ soundEnabled })}
            />
            <FieldSeparator />
            <Toggle
              id="show-sender"
              label="Show sender"
              checked={value.showSender}
              disabled={update.isPending}
              onChange={(showSender) => change({ showSender })}
            />
            <Toggle
              id="show-subject"
              label="Show subject"
              checked={value.showSubject}
              disabled={update.isPending}
              onChange={(showSubject) => change({ showSubject })}
            />
            <Toggle
              id="show-preview"
              label="Show message preview"
              description="The first words of the message. They may appear on a lock screen."
              checked={value.showPreview}
              disabled={update.isPending}
              onChange={(showPreview) => change({ showPreview })}
            />
            <BrowserNotifications />
            <Field orientation="horizontal">
              <Button
                variant="outline"
                disabled={test.isPending}
                onClick={() =>
                  test.mutate(undefined, {
                    onSuccess: () => toast.success("Test notification sent"),
                  })
                }
              >
                Send a test notification
              </Button>
            </Field>
          </FieldGroup>
        )}
      </CardContent>
    </Card>
  )
}

function BrowserNotifications() {
  const [enabled, setEnabled] = useState(browserNotificationsEnabled)
  if (!notificationsSupported()) return null
  const blocked = Notification.permission === "denied"

  return (
    <>
      <FieldSeparator />
      <Toggle
        id="browser-notifications"
        label="Notifications in this browser"
        description={
          blocked
            ? "Blocked by the browser. Allow notifications for this site in the browser's settings, then reload."
            : "Shown while this tab is in the background."
        }
        checked={enabled}
        disabled={blocked}
        onChange={(next) => {
          if (!next) {
            disableBrowserNotifications()
            setEnabled(false)
            return
          }
          // Permission may only be requested from a user gesture like this one.
          void enableBrowserNotifications().then((permission) => {
            setEnabled(permission === "granted")
            if (permission !== "granted") {
              toast.error("The browser did not grant notification permission.")
            }
          })
        }}
      />
    </>
  )
}
