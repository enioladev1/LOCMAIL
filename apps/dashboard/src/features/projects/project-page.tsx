import { Link, useLocation, useParams } from "react-router"

import { Page } from "@/components/page"
import { LoadingRows, QueryError } from "@/components/query-state"
import { Button } from "@/components/ui/button"
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { Inbox } from "@/features/emails/inbox"
import { useProject } from "@/lib/queries"
import { cn } from "@/lib/utils"

import { ProjectHeading } from "./project-heading"
import { ProjectSettingsPanel } from "./project-settings"
import { ProjectSetup } from "./project-setup"
import { ProjectStoragePanel } from "./project-storage"

const TABS = [
  { value: "emails", label: "Emails" },
  { value: "setup", label: "SMTP setup" },
  { value: "storage", label: "Storage" },
  { value: "settings", label: "Settings" },
] as const

type Tab = (typeof TABS)[number]["value"]

export default function ProjectPage() {
  const { projectId = "" } = useParams()
  const { pathname } = useLocation()
  const project = useProject(projectId)
  const segment = pathname.split("/")[3]
  const tab: Tab = TABS.find((item) => item.value === segment)?.value ?? "emails"
  const base = `/projects/${projectId}`

  if (project.isPending) {
    return (
      <Page>
        <LoadingRows />
      </Page>
    )
  }
  if (project.isError) {
    return (
      <Page>
        <QueryError error={project.error} onRetry={() => void project.refetch()} />
        <Button asChild variant="outline" className="self-start">
          <Link to="/projects">Back to projects</Link>
        </Button>
      </Page>
    )
  }

  const data = project.data
  return (
    // The inbox fills the viewport and scrolls inside its panes.
    <div
      className={cn("flex min-w-0 flex-col", tab === "emails" && "h-[calc(100svh-3rem)]")}
    >
      <ProjectHeading project={data} />
      <div
        className={cn(
          "w-full px-3 py-2",
          tab !== "emails" && "mx-auto max-w-6xl px-4 md:px-6"
        )}
      >
        <Tabs value={tab}>
          <TabsList variant="line">
            {TABS.map((item) => (
              <TabsTrigger key={item.value} value={item.value} asChild>
                <Link to={item.value === "emails" ? base : `${base}/${item.value}`}>
                  {item.label}
                </Link>
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
      </div>
      {tab === "emails" ? (
        <div className="min-h-0 flex-1 border-t">
          <Inbox key={projectId} projectId={projectId} basePath={base} />
        </div>
      ) : (
        <Page className="pt-2 md:pt-2">
          {tab === "setup" && <ProjectSetup project={data} />}
          {tab === "storage" && <ProjectStoragePanel project={data} />}
          {tab === "settings" && <ProjectSettingsPanel project={data} />}
        </Page>
      )}
    </div>
  )
}
