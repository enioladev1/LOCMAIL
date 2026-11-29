import { Page, PageHeader } from "@/components/page"
import { LoadingRows, QueryError } from "@/components/query-state"
import { RetentionSelect } from "@/components/retention-select"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field"
import { Table, TableBody, TableCell, TableHead, TableRow } from "@/components/ui/table"
import { formatBytes, formatDateTime } from "@/lib/format"
import { isDesktop } from "@/lib/platform"
import { useSettings, useSystemInfo, useUpdateSettings } from "@/lib/queries"

import { DesktopSettingsCard } from "./desktop-settings"
import { NotificationSettingsCard } from "./notification-settings"

export default function SettingsPage() {
  return (
    <Page>
      <PageHeader title="Settings" />
      <div className="flex w-full max-w-2xl flex-col gap-4">
        {isDesktop && <DesktopSettingsCard />}
        <GeneralCard />
        <NotificationSettingsCard />
        <EngineCard />
      </div>
    </Page>
  )
}

function GeneralCard() {
  const settings = useSettings()
  const update = useUpdateSettings()
  return (
    <Card>
      <CardHeader>
        <CardTitle>General</CardTitle>
      </CardHeader>
      <CardContent>
        {settings.isError ? (
          <QueryError error={settings.error} onRetry={() => void settings.refetch()} />
        ) : !settings.data ? (
          <LoadingRows rows={1} />
        ) : (
          <Field>
            <FieldLabel htmlFor="settings-retention">Keep captured email for</FieldLabel>
            <RetentionSelect
              id="settings-retention"
              className="w-48"
              value={settings.data.general.retentionDays}
              disabled={update.isPending}
              onChange={(retentionDays) =>
                update.mutate({ ...settings.data, general: { retentionDays } })
              }
            />
            <FieldDescription>Projects can override this period.</FieldDescription>
          </Field>
        )}
      </CardContent>
    </Card>
  )
}

function EngineCard() {
  const system = useSystemInfo()
  return (
    <Card>
      <CardHeader>
        <CardTitle>Engine</CardTitle>
        <CardDescription>
          Ports and limits are set in <code className="font-mono">config.toml</code> in
          the data directory, and take effect on restart.
        </CardDescription>
      </CardHeader>
      <CardContent>
        {system.isError ? (
          <QueryError error={system.error} onRetry={() => void system.refetch()} />
        ) : !system.data ? (
          <LoadingRows />
        ) : (
          <Table>
            <TableBody>
              {[
                ["Version", system.data.version],
                ["SMTP server", `${system.data.smtpHost}:${system.data.smtpPort}`],
                ["HTTP port", String(system.data.httpPort)],
                ["Largest message", formatBytes(system.data.maxMessageBytes)],
                [
                  "Managed by",
                  {
                    cli: "A terminal session",
                    service: "The background service",
                    desktop: "The desktop application",
                  }[system.data.managedBy],
                ],
                ["Running since", formatDateTime(system.data.startedAt)],
                ["Data directory", system.data.dataDirectory],
              ].map(([label, value]) => (
                <TableRow key={label}>
                  <TableHead scope="row" className="w-40">
                    {label}
                  </TableHead>
                  <TableCell className="font-mono break-all whitespace-normal">
                    {value}
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
      </CardContent>
    </Card>
  )
}
