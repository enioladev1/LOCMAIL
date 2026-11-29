import { useState } from "react"
import { HugeiconsIcon } from "@hugeicons/react"
import { Folder01Icon, MoreHorizontalIcon } from "@hugeicons/core-free-icons"
import { Link } from "react-router"
import { toast } from "sonner"

import { ConfirmDialog } from "@/components/confirm-dialog"
import { Page, PageHeader, Stat } from "@/components/page"
import { LoadingRows, QueryError } from "@/components/query-state"
import { ProjectRetentionSelect, RetentionSelect } from "@/components/retention-select"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field"
import { Spinner } from "@/components/ui/spinner"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type { ProjectStorage, StorageReport } from "@/lib/api/types"
import { formatBytes, formatNumber, plural } from "@/lib/format"
import {
  useCleanUp,
  useClearAllAttachments,
  useClearAllEmails,
  useClearProjectAttachments,
  useClearProjectEmails,
  useProjects,
  useSettings,
  useStorageReport,
  useUpdateProjectSettings,
  useUpdateSettings,
} from "@/lib/queries"

import { StorageBreakdown } from "./storage-breakdown"

export default function StoragePage() {
  const report = useStorageReport()
  return (
    <Page>
      <PageHeader
        title="Storage Management"
        description={
          report.data && (
            <>
              Stored in <code className="font-mono">{report.data.dataDirectory}</code>
            </>
          )
        }
      />
      {report.isPending ? (
        <LoadingRows rows={6} />
      ) : report.isError ? (
        <QueryError error={report.error} onRetry={() => void report.refetch()} />
      ) : (
        <>
          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            <Stat label="Total emails" value={formatNumber(report.data.emailCount)} />
            <Stat
              label="Total attachments"
              value={formatNumber(report.data.attachmentCount)}
            />
            <Stat
              label="Total application storage"
              value={formatBytes(report.data.totalBytes)}
            />
            <Stat
              label="Email content storage"
              value={formatBytes(report.data.contentBytes)}
            />
            <Stat
              label="Attachment storage"
              value={formatBytes(report.data.attachmentBytes)}
            />
            <Stat
              label="Database storage"
              value={formatBytes(report.data.databaseBytes)}
            />
          </div>
          <div className="grid gap-4 lg:grid-cols-2">
            <Card>
              <CardHeader>
                <CardTitle>Usage</CardTitle>
              </CardHeader>
              <CardContent>
                <StorageBreakdown report={report.data} />
              </CardContent>
            </Card>
            <GlobalActions report={report.data} />
          </div>
          <ProjectTable projects={report.data.projects} />
        </>
      )}
    </Page>
  )
}

function GlobalActions({ report }: { report: StorageReport }) {
  const settings = useSettings()
  const update = useUpdateSettings()
  const cleanUp = useCleanUp()
  const clearEmails = useClearAllEmails()
  const clearAttachments = useClearAllAttachments()

  return (
    <Card>
      <CardHeader>
        <CardTitle>Retention and cleanup</CardTitle>
        <CardDescription>
          Expired mail is removed automatically every few minutes.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <Field>
          <FieldLabel htmlFor="global-retention">Global retention</FieldLabel>
          {settings.data ? (
            <RetentionSelect
              id="global-retention"
              className="w-48"
              value={settings.data.general.retentionDays}
              disabled={update.isPending}
              onChange={(retentionDays) =>
                update.mutate({
                  ...settings.data,
                  general: { retentionDays },
                })
              }
            />
          ) : (
            <Spinner />
          )}
          <FieldDescription>
            Applies to every project without its own period.
          </FieldDescription>
        </Field>
        <div className="flex flex-wrap gap-2">
          <Button
            variant="outline"
            disabled={cleanUp.isPending}
            onClick={() =>
              cleanUp.mutate(undefined, {
                onSuccess: (result) =>
                  toast.success(
                    `Deleted ${plural(result.expiredEmails, "expired email")}`
                  ),
              })
            }
          >
            {cleanUp.isPending && <Spinner data-icon="inline-start" />}
            Delete expired emails
          </Button>
          <ConfirmDialog
            trigger={
              <Button variant="outline" disabled={report.attachmentCount === 0}>
                Clear all attachments
              </Button>
            }
            title="Clear all attachments?"
            description="Attachment files in every project are deleted. Emails, their text and headers are kept."
            confirmLabel="Clear attachments"
            destructive
            onConfirm={async () => {
              const result = await clearAttachments.mutateAsync(undefined)
              toast.success(`Cleared attachments from ${plural(result.emails, "email")}`)
            }}
          />
          <ConfirmDialog
            trigger={
              <Button variant="destructive" disabled={report.emailCount === 0}>
                Clear all emails
              </Button>
            }
            title="Delete every captured email?"
            description="All messages and attachments in every project are permanently removed. Projects and credentials are kept."
            confirmLabel="Delete all emails"
            destructive
            onConfirm={async () => {
              const result = await clearEmails.mutateAsync(undefined)
              toast.success(`Deleted ${plural(result.emails, "email")}`)
            }}
          />
        </div>
      </CardContent>
    </Card>
  )
}

type PendingClear = { project: ProjectStorage; what: "emails" | "attachments" }

function ProjectTable({ projects }: { projects: ProjectStorage[] }) {
  const globalRetention = useSettings().data?.general.retentionDays
  const fullProjects = useProjects().data
  const updateSettings = useUpdateProjectSettings()
  const clearEmails = useClearProjectEmails()
  const clearAttachments = useClearProjectAttachments()
  const [pending, setPending] = useState<PendingClear | null>(null)

  return (
    <Card>
      <CardHeader>
        <CardTitle>By project</CardTitle>
        <CardDescription>
          A project retention period overrides the global one.
        </CardDescription>
      </CardHeader>
      <CardContent>
        {projects.length === 0 ? (
          <Empty>
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <HugeiconsIcon icon={Folder01Icon} />
              </EmptyMedia>
              <EmptyTitle>No projects</EmptyTitle>
              <EmptyDescription>Storage per project appears here.</EmptyDescription>
            </EmptyHeader>
          </Empty>
        ) : (
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Project</TableHead>
                <TableHead className="text-right">Emails</TableHead>
                <TableHead className="text-right">Attachments</TableHead>
                <TableHead className="text-right">Content</TableHead>
                <TableHead className="text-right">Attachment size</TableHead>
                <TableHead>Retention</TableHead>
                <TableHead className="w-10">
                  <span className="sr-only">Actions</span>
                </TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {projects.map((project) => {
                const smtpEnabled = fullProjects?.find((p) => p.id === project.projectId)
                  ?.settings.smtpEnabled
                return (
                  <TableRow key={project.projectId}>
                    <TableCell>
                      <Link
                        to={`/projects/${project.projectId}/storage`}
                        className="font-medium underline-offset-4 hover:underline"
                      >
                        {project.name}
                      </Link>
                    </TableCell>
                    <TableCell className="text-right tabular-nums">
                      {formatNumber(project.emailCount)}
                    </TableCell>
                    <TableCell className="text-right tabular-nums">
                      {formatNumber(project.attachmentCount)}
                    </TableCell>
                    <TableCell className="text-right tabular-nums">
                      {formatBytes(project.contentBytes)}
                    </TableCell>
                    <TableCell className="text-right tabular-nums">
                      {formatBytes(project.attachmentBytes)}
                    </TableCell>
                    <TableCell>
                      <ProjectRetentionSelect
                        aria-label={`Retention for ${project.name}`}
                        className="w-44"
                        value={project.retentionOverride ?? null}
                        inherited={globalRetention}
                        // The other project settings must be known to be preserved.
                        disabled={smtpEnabled === undefined || updateSettings.isPending}
                        onChange={(retentionDays) =>
                          updateSettings.mutate({
                            projectId: project.projectId,
                            settings: {
                              smtpEnabled: smtpEnabled ?? true,
                              retentionDays,
                            },
                          })
                        }
                      />
                    </TableCell>
                    <TableCell>
                      <DropdownMenu>
                        <DropdownMenuTrigger asChild>
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            aria-label={`Clean up ${project.name}`}
                          >
                            <HugeiconsIcon icon={MoreHorizontalIcon} strokeWidth={2} />
                          </Button>
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="end" className="w-44">
                          <DropdownMenuGroup>
                            <DropdownMenuItem
                              disabled={project.attachmentCount === 0}
                              onSelect={() =>
                                setPending({ project, what: "attachments" })
                              }
                            >
                              Clear attachments
                            </DropdownMenuItem>
                            <DropdownMenuItem
                              variant="destructive"
                              disabled={project.emailCount === 0}
                              onSelect={() => setPending({ project, what: "emails" })}
                            >
                              Clear emails
                            </DropdownMenuItem>
                          </DropdownMenuGroup>
                        </DropdownMenuContent>
                      </DropdownMenu>
                    </TableCell>
                  </TableRow>
                )
              })}
            </TableBody>
          </Table>
        )}
      </CardContent>
      <ConfirmDialog
        open={pending !== null}
        onOpenChange={(open) => !open && setPending(null)}
        title={`Clear ${pending?.what ?? ""} in ${pending?.project.name ?? ""}?`}
        description={
          pending?.what === "attachments"
            ? "Attachment files are deleted. Emails, their text and headers are kept."
            : "All captured messages and attachments in this project are permanently removed."
        }
        confirmLabel="Clear"
        destructive
        onConfirm={async () => {
          if (!pending) return
          const action = pending.what === "emails" ? clearEmails : clearAttachments
          await action.mutateAsync(pending.project.projectId)
          toast.success(`Cleared ${pending.what} in ${pending.project.name}`)
        }}
      />
    </Card>
  )
}
