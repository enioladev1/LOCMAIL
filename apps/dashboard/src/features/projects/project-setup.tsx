import { HugeiconsIcon } from "@hugeicons/react"
import { RefreshIcon } from "@hugeicons/core-free-icons"
import { toast } from "sonner"

import { ConfirmDialog } from "@/components/confirm-dialog"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Field, FieldContent, FieldDescription, FieldLabel } from "@/components/ui/field"
import { Switch } from "@/components/ui/switch"
import type { Project } from "@/lib/api/types"
import { formatDateTime } from "@/lib/format"
import { useRotateCredentials, useUpdateProjectSettings } from "@/lib/queries"

import { ConfigSnippets, ConnectionDetails } from "./smtp-config"

export function ProjectSetup({ project }: { project: Project }) {
  const rotate = useRotateCredentials()
  const update = useUpdateProjectSettings()
  const connection = {
    host: project.smtpHost,
    port: project.smtpPort,
    username: project.smtpUsername,
    password: project.smtpPassword,
  }

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <CardHeader>
          <CardTitle>SMTP access</CardTitle>
          <CardDescription>
            Credentials created {formatDateTime(project.credentialCreatedAt)}.{" "}
            {project.credentialLastUsedAt
              ? `Last used ${formatDateTime(project.credentialLastUsedAt)}.`
              : "Not used yet."}
          </CardDescription>
          <CardAction>
            <ConfirmDialog
              trigger={
                <Button variant="outline">
                  <HugeiconsIcon
                    icon={RefreshIcon}
                    strokeWidth={2}
                    data-icon="inline-start"
                  />
                  Rotate credentials
                </Button>
              }
              title="Rotate SMTP credentials?"
              description="The current username and password stop working immediately. Applications must be updated with the new ones."
              confirmLabel="Rotate"
              onConfirm={async () => {
                await rotate.mutateAsync(project.id)
                toast.success("New credentials generated")
              }}
            />
          </CardAction>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <Field orientation="horizontal">
            <FieldContent>
              <FieldLabel htmlFor="smtp-enabled">Accept email</FieldLabel>
              <FieldDescription>
                When off, the SMTP server rejects this project&apos;s credentials.
              </FieldDescription>
            </FieldContent>
            <Switch
              id="smtp-enabled"
              checked={project.settings.smtpEnabled}
              disabled={update.isPending}
              onCheckedChange={(smtpEnabled) =>
                update.mutate({
                  projectId: project.id,
                  settings: { ...project.settings, smtpEnabled },
                })
              }
            />
          </Field>
          <ConnectionDetails connection={connection} />
        </CardContent>
      </Card>
      <Card>
        <CardHeader>
          <CardTitle>Configure your application</CardTitle>
          <CardDescription>Copy the settings for your framework.</CardDescription>
        </CardHeader>
        <CardContent>
          <ConfigSnippets connection={connection} />
        </CardContent>
      </Card>
    </div>
  )
}
