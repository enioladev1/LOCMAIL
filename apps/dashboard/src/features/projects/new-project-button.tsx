import { useState } from "react"
import { HugeiconsIcon } from "@hugeicons/react"
import { Add01Icon } from "@hugeicons/core-free-icons"
import { useNavigate } from "react-router"

import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"
import { Spinner } from "@/components/ui/spinner"
import { useCreateProject } from "@/lib/queries"

import { ProjectForm } from "./project-form"

/** Creates a project, then opens its SMTP setup. */
export function NewProjectButton({ label = "New project" }: { label?: string }) {
  const create = useCreateProject()
  const navigate = useNavigate()
  const [open, setOpen] = useState(false)

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        setOpen(next)
        if (!next) create.reset()
      }}
    >
      <DialogTrigger asChild>
        <Button>
          <HugeiconsIcon icon={Add01Icon} strokeWidth={2} data-icon="inline-start" />
          {label}
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>New project</DialogTitle>
          <DialogDescription>
            Each project gets its own SMTP credentials and an isolated inbox.
          </DialogDescription>
        </DialogHeader>
        <ProjectForm
          error={create.error}
          onSubmit={(details) => {
            // Not `mutate` callbacks: those are dropped if this button unmounts
            // while the project list refreshes.
            void create.mutateAsync(details).then(
              (project) => {
                setOpen(false)
                void navigate(`/projects/${project.id}/setup`)
              },
              // Shown in the form through `create.error`.
              () => {}
            )
          }}
          footer={(canSubmit) => (
            <DialogFooter>
              <Button type="submit" disabled={!canSubmit || create.isPending}>
                {create.isPending && <Spinner data-icon="inline-start" />}
                Create project
              </Button>
            </DialogFooter>
          )}
        />
      </DialogContent>
    </Dialog>
  )
}
