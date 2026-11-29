import { toast } from "sonner"

import { ConfirmDialog } from "@/components/confirm-dialog"
import { Stat } from "@/components/page"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import type { Project } from "@/lib/api/types"
import { formatBytes, formatNumber, plural } from "@/lib/format"
import { useClearProjectAttachments, useClearProjectEmails } from "@/lib/queries"

export function ProjectStoragePanel({ project }: { project: Project }) {
  const clearEmails = useClearProjectEmails()
  const clearAttachments = useClearProjectAttachments()
  const { usage } = project

  return (
    <div className="flex flex-col gap-4">
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <Stat label="Emails" value={formatNumber(usage.emailCount)} />
        <Stat label="Message content" value={formatBytes(usage.contentBytes)} />
        <Stat label="Attachments" value={formatNumber(usage.attachmentCount)} />
        <Stat label="Attachment size" value={formatBytes(usage.attachmentBytes)} />
      </div>
      <Card>
        <CardHeader>
          <CardTitle>Free up space</CardTitle>
          <CardDescription>These actions apply only to {project.name}.</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-wrap gap-2">
          <ConfirmDialog
            trigger={
              <Button variant="outline" disabled={usage.attachmentCount === 0}>
                Clear attachments
              </Button>
            }
            title="Clear all attachments?"
            description="Attachment files are deleted. The emails, their text and headers are kept."
            confirmLabel="Clear attachments"
            destructive
            onConfirm={async () => {
              const result = await clearAttachments.mutateAsync(project.id)
              toast.success(`Cleared attachments from ${plural(result.emails, "email")}`)
            }}
          />
          <ConfirmDialog
            trigger={
              <Button variant="destructive" disabled={usage.emailCount === 0}>
                Clear emails
              </Button>
            }
            title="Delete every email in this project?"
            description="All captured messages and attachments are permanently removed."
            confirmLabel="Delete emails"
            destructive
            onConfirm={async () => {
              const result = await clearEmails.mutateAsync(project.id)
              toast.success(`Deleted ${plural(result.emails, "email")}`)
            }}
          />
        </CardContent>
      </Card>
    </div>
  )
}
