/** Desktop only: how the application manages the engine. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"

import { LoadingRows, QueryError } from "@/components/query-state"
import { Badge } from "@/components/ui/badge"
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
import { engineStatusKey, useEngineStatus } from "@/features/desktop/use-engine-status"
import { errorMessage } from "@/lib/api/client"
import { desktop, type DesktopSettings } from "@/lib/platform"

const settingsKey = ["desktop", "settings"] as const

const OPTIONS: { key: keyof DesktopSettings; label: string; description: string }[] = [
  {
    key: "backgroundEngine",
    label: "Background engine",
    description:
      "Keep receiving email after the window is closed. When off, closing the application stops the engine it started.",
  },
  {
    key: "launchAtLogin",
    label: "Start at sign-in",
    description: "Open LOC MAIL automatically when you sign in to this computer.",
  },
  {
    key: "startHidden",
    label: "Start in the tray",
    description: "Do not show the window when the application starts.",
  },
]

export function DesktopSettingsCard() {
  const client = useQueryClient()
  const settings = useQuery({ queryKey: settingsKey, queryFn: desktop.settings })
  const status = useEngineStatus()
  const save = useMutation({
    mutationFn: desktop.saveSettings,
    onSuccess: (saved) => client.setQueryData(settingsKey, saved),
    onError: (error) => toast.error(errorMessage(error)),
  })
  const stop = useMutation({
    mutationFn: desktop.stop,
    onSuccess: () => client.invalidateQueries({ queryKey: engineStatusKey }),
    onError: (error) => toast.error(errorMessage(error)),
  })
  const independent =
    status.data?.managedBy === "service" || status.data?.managedBy === "cli"

  return (
    <Card>
      <CardHeader>
        <CardTitle>Desktop application</CardTitle>
        <CardDescription>How this app starts and stops the engine.</CardDescription>
      </CardHeader>
      <CardContent>
        {settings.isError ? (
          <QueryError error={settings.error} onRetry={() => void settings.refetch()} />
        ) : !settings.data ? (
          <LoadingRows />
        ) : (
          <FieldGroup>
            {OPTIONS.map((option) => (
              <Field key={option.key} orientation="horizontal">
                <FieldContent>
                  <FieldLabel htmlFor={option.key}>{option.label}</FieldLabel>
                  <FieldDescription>{option.description}</FieldDescription>
                </FieldContent>
                <Switch
                  id={option.key}
                  checked={settings.data[option.key]}
                  disabled={save.isPending}
                  onCheckedChange={(checked) =>
                    save.mutate({ ...settings.data, [option.key]: checked })
                  }
                />
              </Field>
            ))}
            <FieldSeparator />
            <Field orientation="horizontal">
              <FieldContent>
                <FieldLabel>
                  Engine
                  <Badge variant={status.data?.running ? "secondary" : "destructive"}>
                    {status.data?.running ? "Running" : "Stopped"}
                  </Badge>
                </FieldLabel>
                <FieldDescription>
                  {independent
                    ? "Installed or started separately; this app connects to it and never stops it on exit."
                    : "Started by this application."}
                </FieldDescription>
              </FieldContent>
              <Button
                variant="outline"
                disabled={independent || stop.isPending || !status.data?.running}
                onClick={() => stop.mutate()}
              >
                Stop engine
              </Button>
            </Field>
          </FieldGroup>
        )}
      </CardContent>
    </Card>
  )
}
