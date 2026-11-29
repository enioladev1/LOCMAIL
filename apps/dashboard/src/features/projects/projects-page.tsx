import { useState, type MouseEvent } from "react"
import { HugeiconsIcon } from "@hugeicons/react"
import {
  Delete02Icon,
  Folder01Icon,
  MailOpen01Icon,
  MoreHorizontalIcon,
  ServerStack01Icon,
  Settings01Icon,
} from "@hugeicons/core-free-icons"
import { Link, useNavigate } from "react-router"

import { ConfirmDialog } from "@/components/confirm-dialog"
import { Page, PageHeader } from "@/components/page"
import { LoadingRows, QueryError } from "@/components/query-state"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type { Project } from "@/lib/api/types"
import { formatBytes, formatDate, formatNumber } from "@/lib/format"
import { useDeleteProject, useProjects } from "@/lib/queries"

import { NewProjectButton } from "./new-project-button"

/**
 * Whether a click landed on the row itself rather than on one of its controls.
 * The name stays a link, so keyboard users need nothing extra.
 */
function isRowClick(event: MouseEvent<HTMLTableRowElement>): boolean {
  const target = event.target as Element
  // React also bubbles clicks from the actions menu, which is rendered elsewhere
  // in the document.
  if (!event.currentTarget.contains(target)) return false
  if (target.closest("a, button")) return false
  // Selecting text is not a click.
  return !window.getSelection()?.toString()
}

export default function ProjectsPage() {
  const projects = useProjects()
  const remove = useDeleteProject()
  const navigate = useNavigate()
  const [deleting, setDeleting] = useState<Project | null>(null)

  return (
    <Page>
      <PageHeader
        title="Projects"
        description="Each project has its own SMTP credentials and inbox. All share one port."
        actions={<NewProjectButton />}
      />
      {projects.isPending ? (
        <LoadingRows />
      ) : projects.isError ? (
        <QueryError error={projects.error} onRetry={() => void projects.refetch()} />
      ) : projects.data.length === 0 ? (
        <Empty className="border border-dashed">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <HugeiconsIcon icon={Folder01Icon} />
            </EmptyMedia>
            <EmptyTitle>No projects yet</EmptyTitle>
            <EmptyDescription>
              Create a project to get SMTP credentials, then send it a test email.
            </EmptyDescription>
          </EmptyHeader>
          <EmptyContent>
            <NewProjectButton label="Create your first project" />
          </EmptyContent>
        </Empty>
      ) : (
        <Card>
          <CardContent>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Project</TableHead>
                  <TableHead>SMTP</TableHead>
                  <TableHead className="text-right">Emails</TableHead>
                  <TableHead className="text-right">Storage</TableHead>
                  <TableHead>Created</TableHead>
                  <TableHead className="w-10">
                    <span className="sr-only">Actions</span>
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {projects.data.map((project) => (
                  <TableRow
                    key={project.id}
                    className="cursor-pointer"
                    onClick={(event) => {
                      if (isRowClick(event)) void navigate(`/projects/${project.id}`)
                    }}
                  >
                    <TableCell className="max-w-72 whitespace-normal">
                      <Link
                        to={`/projects/${project.id}`}
                        className="font-medium underline-offset-4 hover:underline"
                      >
                        {project.name}
                      </Link>
                      {project.description && (
                        <p className="line-clamp-1 text-muted-foreground">
                          {project.description}
                        </p>
                      )}
                    </TableCell>
                    <TableCell>
                      <Badge
                        variant={project.settings.smtpEnabled ? "secondary" : "outline"}
                      >
                        {project.settings.smtpEnabled ? "Enabled" : "Disabled"}
                      </Badge>
                    </TableCell>
                    <TableCell className="text-right tabular-nums">
                      {formatNumber(project.usage.emailCount)}
                      {project.usage.unreadCount > 0 && (
                        <span className="text-muted-foreground">
                          {" "}
                          ({formatNumber(project.usage.unreadCount)} unread)
                        </span>
                      )}
                    </TableCell>
                    <TableCell className="text-right tabular-nums">
                      {formatBytes(
                        project.usage.contentBytes + project.usage.attachmentBytes
                      )}
                    </TableCell>
                    <TableCell>{formatDate(project.createdAt)}</TableCell>
                    <TableCell>
                      <DropdownMenu>
                        <DropdownMenuTrigger asChild>
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            aria-label={`Actions for ${project.name}`}
                          >
                            <HugeiconsIcon icon={MoreHorizontalIcon} strokeWidth={2} />
                          </Button>
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="end">
                          <DropdownMenuGroup>
                            <DropdownMenuItem
                              onSelect={() => void navigate(`/projects/${project.id}`)}
                            >
                              <HugeiconsIcon icon={MailOpen01Icon} strokeWidth={2} />
                              View emails
                            </DropdownMenuItem>
                            <DropdownMenuItem
                              onSelect={() =>
                                void navigate(`/projects/${project.id}/setup`)
                              }
                            >
                              <HugeiconsIcon icon={ServerStack01Icon} strokeWidth={2} />
                              SMTP setup
                            </DropdownMenuItem>
                            <DropdownMenuItem
                              onSelect={() =>
                                void navigate(`/projects/${project.id}/settings`)
                              }
                            >
                              <HugeiconsIcon icon={Settings01Icon} strokeWidth={2} />
                              Edit project
                            </DropdownMenuItem>
                          </DropdownMenuGroup>
                          <DropdownMenuSeparator />
                          <DropdownMenuGroup>
                            <DropdownMenuItem
                              variant="destructive"
                              onSelect={() => setDeleting(project)}
                            >
                              <HugeiconsIcon icon={Delete02Icon} strokeWidth={2} />
                              Delete
                            </DropdownMenuItem>
                          </DropdownMenuGroup>
                        </DropdownMenuContent>
                      </DropdownMenu>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
      )}
      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title={`Delete ${deleting?.name ?? "project"}?`}
        description="Its SMTP credentials, captured emails and attachments are permanently removed."
        confirmLabel="Delete project"
        destructive
        onConfirm={async () => {
          if (deleting) await remove.mutateAsync(deleting.id)
        }}
      />
    </Page>
  )
}
