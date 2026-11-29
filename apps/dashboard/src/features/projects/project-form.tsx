/** The name and description form shared by creating and editing a project. */
import { useId, useState, type ReactNode } from "react"

import { Field, FieldError, FieldGroup, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { Textarea } from "@/components/ui/textarea"
import { errorMessage } from "@/lib/api/client"
import type { ProjectDetails } from "@/lib/api/types"

export function ProjectForm({
  initial,
  error,
  onSubmit,
  footer,
}: {
  initial?: ProjectDetails
  error: unknown
  onSubmit: (details: ProjectDetails) => void
  /** Rendered inside the form so that its submit button works. */
  footer: (canSubmit: boolean) => ReactNode
}) {
  const id = useId()
  const [name, setName] = useState(initial?.name ?? "")
  const [description, setDescription] = useState(initial?.description ?? "")

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault()
        onSubmit({ name: name.trim(), description: description.trim() })
      }}
    >
      <FieldGroup>
        <Field data-invalid={error ? true : undefined}>
          <FieldLabel htmlFor={`${id}-name`}>Name</FieldLabel>
          <Input
            id={`${id}-name`}
            value={name}
            onChange={(event) => setName(event.target.value)}
            maxLength={100}
            placeholder="My application"
            autoComplete="off"
            aria-invalid={error ? true : undefined}
            required
          />
          {error ? <FieldError>{errorMessage(error)}</FieldError> : null}
        </Field>
        <Field>
          <FieldLabel htmlFor={`${id}-description`}>Description</FieldLabel>
          <Textarea
            id={`${id}-description`}
            value={description}
            onChange={(event) => setDescription(event.target.value)}
            maxLength={500}
            placeholder="Optional"
          />
        </Field>
        {footer(name.trim().length > 0)}
      </FieldGroup>
    </form>
  )
}
