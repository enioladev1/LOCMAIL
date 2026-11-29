import { useNavigate } from "react-router"
import { toast } from "sonner"

import { ConfirmDialog } from "@/components/confirm-dialog"
import { ProjectRetentionSelect } from "@/components/retention-select"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field"
import { Spinner } from "@/components/ui/spinner"
import type { Project } from "@/lib/api/types"
import {
  useDeleteProject,
  useSettings,
  useUpdateProject,
  useUpdateProjectSettings,
} from "@/lib/queries"

import { ProjectForm } from "./project-form"

export function ProjectSettingsPanel({ project }: { project: Project }) {
  const navigate = useNavigate()
  const update = useUpdateProject(project.id)
  const updateSettings = useUpdateProjectSettings()
  const remove = useDeleteProject()
  const globalRetention = useSettings().data?.general.retentionDays

  return (
    <div className="flex max-w-2xl flex-col gap-4">
      <Card>
        <CardHeader>
          <CardTitle>Details</CardTitle>
        </CardHeader>
        <CardContent>
          <ProjectForm
            key={project.updatedAt}
            initial={{ name: project.name, description: project.description }}
            error={update.error}
            onSubmit={(details) =>
              update.mutate(details, {
                onSuccess: () => toast.success("Project saved"),
              })
            }
            footer={(canSubmit) => (
              <Field orientation="horizontal">
                <Button type="submit" disabled={!canSubmit || update.isPending}>
                  {update.isPending && <Spinner data-icon="inline-start" />}
                  Save changes
                </Button>
              </Field>
            )}
          />
        </CardContent>
      </Card>
      <Card>
        <CardHeader>
          <CardTitle>Retention</CardTitle>
          <CardDescription>
            Expired messages and their attachments are deleted automatically.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <Field>
            <FieldLabel htmlFor="project-retention">Keep messages for</FieldLabel>
            <ProjectRetentionSelect
              id="project-retention"
              className="w-56"
              value={project.settings.retentionDays ?? null}
              inherited={globalRetention}
              disabled={updateSettings.isPending}
              onChange={(retentionDays) =>
                updateSettings.mutate({
                  projectId: project.id,
                  settings: { ...project.settings, retentionDays },
                })
              }
            />
            <FieldDescription>
              A project period overrides the global one.
            </FieldDescription>
          </Field>
        </CardContent>
      </Card>
      <Card>
        <CardHeader>
          <CardTitle>Delete project</CardTitle>
          <CardDescription>
            Removes its credentials, captured emails and attachments permanently.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <ConfirmDialog
            trigger={<Button variant="destructive">Delete project</Button>}
            title={`Delete ${project.name}?`}
            description="This cannot be undone."
            confirmLabel="Delete project"
            destructive
            onConfirm={async () => {
              await remove.mutateAsync(project.id)
              await navigate("/projects", { replace: true })
            }}
          />
        </CardContent>
      </Card>
    </div>
  )
}
