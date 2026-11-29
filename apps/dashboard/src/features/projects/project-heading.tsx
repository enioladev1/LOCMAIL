import { Badge } from "@/components/ui/badge"
import { HeaderContent } from "@/features/layout/header-content"
import type { Project } from "@/lib/api/types"
import { useDocumentTitle } from "@/lib/use-document-title"

/** The project's title, placed in the top bar to leave the page for content. */
export function ProjectHeading({ project }: { project: Project }) {
  useDocumentTitle(project.name)
  return (
    <HeaderContent>
      <h1 className="truncate text-sm font-semibold tracking-tight">{project.name}</h1>
      {!project.settings.smtpEnabled && (
        <Badge variant="destructive">SMTP disabled</Badge>
      )}
      {project.description && (
        <p
          className="hidden min-w-0 flex-1 truncate text-xs text-muted-foreground md:block"
          title={project.description}
        >
          {project.description}
        </p>
      )}
    </HeaderContent>
  )
}
